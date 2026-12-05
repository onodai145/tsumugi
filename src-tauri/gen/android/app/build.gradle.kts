import java.io.FileInputStream
import java.util.Properties
import java.util.zip.ZipFile

plugins {
    id("com.android.application")
    id("org.jetbrains.kotlin.android")
    id("rust")
}

val tauriProperties = Properties().apply {
    val propFile = file("tauri.properties")
    if (propFile.exists()) {
        propFile.inputStream().use { load(it) }
    }
}

android {
    compileSdk = 36
    namespace = "com.onodai.tsumugi"
    defaultConfig {
        manifestPlaceholders["usesCleartextTraffic"] = "false"
        applicationId = "com.onodai.tsumugi"
        // rodio(通知音のネイティブ再生, Issue #12)のAndroidバックエンド(Oboe)がビルド時に
        // AAudioを無条件でリンクするため、AAudioが存在しないAPI24/25はビルドできない
        // (リンクエラー: unable to find library -laaudio)。AAudioはAPI26(Android 8.0)から。
        minSdk = 26
        targetSdk = 36
        versionCode = tauriProperties.getProperty("tauri.android.versionCode", "1").toInt()
        versionName = tauriProperties.getProperty("tauri.android.versionName", "1.0")
    }
    // リリース署名鍵。ローカル開発では keystore.properties が無くても
    // (release ビルドタイプを使わない限り)壊れないよう null許容で読む。
    // CI では release.yml が gen/android/keystore.properties を都度生成する。
    signingConfigs {
        create("release") {
            val keystorePropertiesFile = rootProject.file("keystore.properties")
            val keystoreProperties = Properties()
            if (keystorePropertiesFile.exists()) {
                keystoreProperties.load(FileInputStream(keystorePropertiesFile))
            }
            keyAlias = keystoreProperties["keyAlias"] as String?
            keyPassword = keystoreProperties["password"] as String?
            storeFile = (keystoreProperties["storeFile"] as String?)?.let { file(it) }
            storePassword = keystoreProperties["password"] as String?
        }
    }
    buildTypes {
        getByName("debug") {
            applicationIdSuffix = ".debug"
            manifestPlaceholders["usesCleartextTraffic"] = "true"
            isDebuggable = true
            isJniDebuggable = true
            isMinifyEnabled = false
            packaging {                jniLibs.keepDebugSymbols.add("*/arm64-v8a/*.so")
                jniLibs.keepDebugSymbols.add("*/armeabi-v7a/*.so")
                jniLibs.keepDebugSymbols.add("*/x86/*.so")
                jniLibs.keepDebugSymbols.add("*/x86_64/*.so")
            }
        }
        getByName("release") {
            signingConfig = signingConfigs.getByName("release")
            isMinifyEnabled = true
            proguardFiles(
                *fileTree(".") { include("**/*.pro") }
                    .plus(getDefaultProguardFile("proguard-android-optimize.txt"))
                    .toList().toTypedArray()
            )
        }
    }
    kotlinOptions {
        jvmTarget = "1.8"
    }
    buildFeatures {
        buildConfig = true
    }
}

// 内蔵 VOICEVOX CORE(Issue #625 段階3)の libvoicevox_core.so は、共有の libc++_shared.so を要求する。
// アプリ本体は静的 libc++ なので、NDK のものを、ビルド時にコピーして APK に入れる(バイナリはリポジトリに入れない)。
// 64bit の ABI だけ(内蔵は arm64 と x86_64 でだけ使える)。NDK は CI・ローカルとも、環境変数で r27c を指す(CLAUDE.md)。
val voicevoxLibcxxDir = layout.buildDirectory.dir("generated/voicevoxLibcxx")
// コピー元の NDK。環境変数があればそれ、無ければ AGP の既定の NDK。ただし後者は、r27c(27.x)でなければ止める
// (別の版の libc++_shared.so が黙って入るのを防ぐ。llama.cpp の NDK の件と同じ種類の不一致)。
// プロバイダーにして、タスクが要るときにだけ評価する(NDK が無くても、`gradlew tasks` などは動く)。
val voicevoxNdkRoot = providers.provider {
    val fromEnv = listOf("ANDROID_NDK_ROOT", "ANDROID_NDK_HOME", "NDK_HOME")
        .firstNotNullOfOrNull { System.getenv(it)?.takeIf { v -> v.isNotBlank() } }
    if (fromEnv != null) {
        File(fromEnv).absolutePath
    } else {
        val dir = try { android.ndkDirectory } catch (e: Exception) { null }
        if (dir == null || !dir.name.startsWith("27.")) {
            throw GradleException("NDK が r27c(27.x)として見つかりません(AGP の既定: ${dir ?: "未インストール"})。ANDROID_NDK_ROOT で r27c を指してください(CLAUDE.md の Android の節)")
        }
        dir.absolutePath
    }
}
val copyLibcxxShared by tasks.registering {
    val outDir = voicevoxLibcxxDir
    val ndkRoot = voicevoxNdkRoot
    outputs.dir(outDir)
    // NDK を替えたら、コピーし直す(入力に無いと、出力が残っている間は UP-TO-DATE のまま、古い版の libc++ が入り続ける)。
    inputs.property("ndkRoot", ndkRoot)
    doLast {
        val ndk = File(ndkRoot.get())
        val prebuilt = File(ndk, "toolchains/llvm/prebuilt").listFiles()?.firstOrNull()
            ?: throw GradleException("NDK の toolchains/llvm/prebuilt が見つかりません: $ndk")
        val out = outDir.get().asFile
        mapOf("arm64-v8a" to "aarch64-linux-android", "x86_64" to "x86_64-linux-android").forEach { (abi, triple) ->
            val src = File(prebuilt, "sysroot/usr/lib/$triple/libc++_shared.so")
            if (!src.isFile) throw GradleException("libc++_shared.so が見つかりません: $src")
            File(out, abi).mkdirs()
            src.copyTo(File(out, "$abi/libc++_shared.so"), overwrite = true)
        }
    }
}
android.sourceSets.getByName("main").jniLibs.srcDir(voicevoxLibcxxDir)
tasks.configureEach {
    if (name.startsWith("merge") && name.endsWith("JniLibFolders")) dependsOn(copyLibcxxShared)
}

rust {
    rootDirRel = "../../../"
}

// rustls-platform-verifier(Issue #539)の Kotlin コンポーネント。Rust 側の証明書検証が JNI で呼ぶ。
// バージョンは Cargo.lock の rustls-platform-verifier-android に必ず合わせる(違うと実行時にクラッシュする)。
repositories {
    maven {
        url = uri("https://github.com/rustls/rustls-platform-verifier/raw/maven-archive/android-release-support/maven/")
        // 可変のブランチ(raw.githubusercontent)から取るのは、このグループだけにする。ほかの依存が、公式のリポジトリに
        // 無かったときに、ここまで探しに来ないようにする。
        content {
            includeGroup("org.rustls")
        }
    }
}

abstract class RustlsVersion : ValueSource<String, RustlsVersion.Params> {
    interface Params : ValueSourceParameters {
        val lockFile: RegularFileProperty
    }

    companion object {
        const val CRATE_NAME = "rustls-platform-verifier-android"
    }

    override fun obtain(): String {
        val lines = parameters.lockFile.get().asFile.readLines()
        val nameIdxs = lines.indices.filter { lines[it].trim() == "name = \"$CRATE_NAME\"" }
        // Cargo.lock は版の昇順なので、複数あると先頭は古い版になる。どれがリンクされるか分からないので、止める。
        if (nameIdxs.size > 1) {
            error("$CRATE_NAME が Cargo.lock に ${nameIdxs.size} 個ある。Kotlin コンポーネントの版を 1 つに決められない")
        }
        val version = nameIdxs.firstOrNull()?.let { nameIdx ->
            lines.drop(nameIdx + 1)
                .firstOrNull { it.trimStart().startsWith("version = ") }
                ?.substringAfter('"', "")
                ?.substringBefore('"', "")
                ?.takeIf { it.isNotEmpty() }
        }
        return version ?: error("$CRATE_NAME not found in Cargo.lock")
    }
}

val rustlsPlatformVerifierVersion = providers.of(RustlsVersion::class.java) {
    parameters.lockFile.set(layout.projectDirectory.file("../../../Cargo.lock"))
}

configurations.configureEach {
    resolutionStrategy.eachDependency {
        // 公式の README は group を resolutionStrategy では `org.rustls`、依存の宣言では `rustls` と書いていて(実際は org.rustls。
        // maven-archive ブランチの配置で確認済み)、食い違うので、名前だけで判定する。
        if (requested.name == "rustls-platform-verifier") {
            useVersion(rustlsPlatformVerifierVersion.get())
            because("native component version must be identical to version of ${RustlsVersion.CRATE_NAME}")
        }
    }
}

// Network Security Config(Issue #539)。アプリが `android:networkSecurityConfig` を持つと、ライブラリ(AAR)が同梱する
// 同名の `res/xml/network_security_config.xml` を上書きする。ライブラリの設定は、CRL を HTTP で配る CA のホストにだけ
// クリアテキストを許可するもので、これが無いと、OCSP の URL が無い証明書(Let's Encrypt、Google Trust Services など)の
// 失効確認(CRL の取得)が Android に止められ、検証器が `Revoked` を返して接続できなくなる(上流 Issue #221)。
// そこで AAR の設定を取り出して、次の 2 点だけを足したものをビルド時に作る(ホストの一覧がライブラリの版に追従する)。
//   - `<base-config>` が、システム CA に加えてユーザー CA も信頼する(私的 CA の接続と、WebView の画像のため)
//   - クリアテキストの既定は、これまでの `usesCleartextTraffic` と同じ(リリースは禁止、デバッグは開発サーバーのため許可)。
//     NSC があると `usesCleartextTraffic` は無視されるので、ここで同じ値を再現する。
val rustlsPlatformVerifierAar = configurations.detachedConfiguration(
    dependencies.create("org.rustls:rustls-platform-verifier:${rustlsPlatformVerifierVersion.get()}@aar")
)

abstract class GenerateNetworkSecurityConfig : DefaultTask() {
    @get:InputFiles
    abstract val aar: ConfigurableFileCollection

    @get:Input
    abstract val cleartextByDefault: Property<Boolean>

    @get:OutputDirectory
    abstract val outputDir: DirectoryProperty

    @TaskAction
    fun generate() {
        val marker = "<base-config cleartextTrafficPermitted=\"false\" />"
        val original = ZipFile(aar.singleFile).use { zip ->
            val entry = zip.getEntry("res/xml/network_security_config.xml")
                ?: throw GradleException("AAR に res/xml/network_security_config.xml が無い: ${aar.singleFile}")
            zip.getInputStream(entry).bufferedReader().use { it.readText() }
        }
        if (!original.contains(marker)) {
            throw GradleException("AAR の network_security_config.xml の形が変わった($marker が無い)。build.gradle.kts の生成処理を直すこと")
        }
        val baseConfig = """<base-config cleartextTrafficPermitted="${cleartextByDefault.get()}">
        <trust-anchors>
            <certificates src="system" />
            <certificates src="user" />
        </trust-anchors>
    </base-config>"""
        val file = File(outputDir.get().asFile, "xml/network_security_config.xml")
        file.parentFile.mkdirs()
        file.writeText(original.replace(marker, baseConfig))
    }
}

androidComponents {
    onVariants { variant ->
        val generate = tasks.register<GenerateNetworkSecurityConfig>(
            "generate${variant.name.replaceFirstChar { it.uppercase() }}NetworkSecurityConfig"
        ) {
            aar.from(rustlsPlatformVerifierAar)
            cleartextByDefault.set(variant.buildType == "debug")
        }
        variant.sources.res?.addGeneratedSourceDirectory(generate, GenerateNetworkSecurityConfig::outputDir)
    }
}

dependencies {
    implementation("org.rustls:rustls-platform-verifier")
    implementation("androidx.webkit:webkit:1.14.0")
    implementation("androidx.appcompat:appcompat:1.7.1")
    implementation("androidx.activity:activity-ktx:1.10.1")
    implementation("com.google.android.material:material:1.12.0")
    implementation("androidx.lifecycle:lifecycle-process:2.10.0")
    testImplementation("junit:junit:4.13.2")
    androidTestImplementation("androidx.test.ext:junit:1.1.4")
    androidTestImplementation("androidx.test.espresso:espresso-core:3.5.0")
}

apply(from = "tauri.build.gradle.kts")

// 依存のライセンスの一覧(Issue #747)。実行時の依存は増えない。
// `./gradlew :app:licenseeAndroidUniversalRelease` の出力を frontend/scripts/android-licenses.mjs で変換する。
apply(plugin = "app.cash.licensee")
configure<app.cash.licensee.LicenseeExtension> {
    allow("Apache-2.0")
    // POM にライセンスの記載がない(本体は Apache-2.0 OR MIT)。
    allowDependency("org.rustls", "rustls-platform-verifier", rustlsPlatformVerifierVersion.get()) {
        because("Apache-2.0 OR MIT")
    }
}

// 依存に付属する NOTICE を集める(Issue #747)。Apache-2.0 の依存が引き継ぎを求めることがある。
// AAR は中のクラスの jar だけを見る。出力は frontend/scripts/android-licenses.mjs が一覧に入れる。
tasks.register("collectDependencyNotices") {
    val output = layout.buildDirectory.file("reports/dependency-notices.json")
    outputs.file(output)
    outputs.upToDateWhen { false }
    doLast {
        val artifacts = configurations.getByName("universalReleaseRuntimeClasspath").incoming.artifactView {
            attributes.attribute(Attribute.of("artifactType", String::class.java), "android-classes-jar")
            componentFilter { it is ModuleComponentIdentifier }
        }.artifacts
        val notices = sortedMapOf<String, String>()
        for (artifact in artifacts) {
            val id = artifact.id.componentIdentifier as ModuleComponentIdentifier
            val texts = zipTree(artifact.file).matching { include("NOTICE*", "META-INF/NOTICE*") }
                .files.sortedBy { it.name }.map { it.readText().trim() }
            if (texts.isNotEmpty()) notices["${id.group}:${id.module}"] = texts.joinToString("\n\n")
        }
        output.get().asFile.apply { parentFile.mkdirs() }.writeText(groovy.json.JsonOutput.toJson(notices))
    }
}
