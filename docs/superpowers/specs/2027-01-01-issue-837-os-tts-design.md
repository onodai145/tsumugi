# 読み上げで OS 標準の TTS を使う 設計 (Issue #837)

## 背景と目的

読み上げ(Issue #625)のエンジンは、外部の VOICEVOX 互換エンジンと内蔵の VOICEVOX CORE の 2 つで、どちらも
準備(サーバーの起動か、取得)が要る。3 つ目として、OS に標準で入っている音声合成を使えるようにする。

## 決定事項(合意済み)

- 対応 OS は Linux・Windows・macOS・Android を 1 つの PR で入れる。
- Linux は speech-dispatcher を使う。

## エンジン

`SpeechEngineKind::Os`(保存される値は `"os"`。知らない値として読む古い版では `external` になる)。
実装は `tts/os/` に置く。

| OS | 使うもの | 音の出し方 |
|---|---|---|
| Windows | WinRT `Windows.Media.SpeechSynthesis.SpeechSynthesizer` | WAV を受け取り、読み上げレーンで再生 |
| macOS | `/usr/bin/say` | WAV を一時ファイルに書かせ、読み上げレーンで再生 |
| Android | `android.speech.tts.TextToSpeech.synthesizeToFile`(`plugins/tauri-plugin-os-tts`) | 同上 |
| Linux | speech-dispatcher(SSIP) | speech-dispatcher が自分で鳴らす |

### Linux: 自分で鳴らすエンジン

speech-dispatcher は、音声をクライアントに返さない(出力は output module が行う)。そのため
`SpeechEngine` に「自分で鳴らす」経路(`direct`)を足す。ワーカーは、この経路のエンジンでは、先読みと読み上げレーンを
使わず、1 件を話し終えるまで待つ。停止は、エンジンに停止を伝えて、`CANCEL self` を送る。

- 打ち切りの上限は、読み上げが始まって(`701 BEGIN`)から「文字数 × 1.0 秒 ÷ 話速 + 5 秒」。始まるまで(他のクライアントの読み上げを待つ間)は 120 秒。超えたら停止を伝え、失敗として数える。
- 停止を伝えてから戻るのを待つのは 2 秒まで。
- 成否の数え方は、ほかのエンジンと同じ(連続 3 回の失敗で `Error` にして待ち項目を捨てる)。他のクライアントに
  取り消された場合は、成功として次へ進む。

- 本文は、NFKC で正規化したうえで、`` ` `` `$` `\` `"` を空白にして送る。出力モジュール(`sd_generic`)が本文を
  シェルのコマンドに埋め込むため。サーバー側も NFKC で正規化するので、全角などの別表記も対象になる。
- `spd-say` も `libspeechd` も使わず、ソケットに SSIP を直接話す。`spd-say` の停止・取り消しに頼ると、
  スクリーンリーダーなど他のクライアントの読み上げを止める恐れがある。`CANCEL self` は自分の分だけを取り消す。
  GPL の `spd-say` や `libspeechd` への依存も増えない。
- ソケットは `SPEECHD_ADDRESS`(`unix_socket:` のみ)、無ければ `$XDG_RUNTIME_DIR/speech-dispatcher/speechd.sock`。
  繋がらなければ `speech-dispatcher --spawn` を実行して繋ぎ直す。
- 優先度は `text`(他のクライアントの読み上げを取り消しにくい、通常の内容の優先度)。
- 話速は `RATE = 100 × log2(話速)`。音量は 100% 未満のときだけ `VOLUME = 200 × 音量 - 100` を送る。
  SSIP の音量の既定は最大の 100 なので、**Linux では 100% より大きくできない**。
- 本文は行ごとに送り、`.` で始まる行には `.` を足す。声の名前に制御文字があれば送らない(コマンドの注入を防ぐ)。

## 声

- 声の ID は `os:` + OS の声の名前。VOICEVOX の声の ID(数値)と混ざらないようにする。エンジンを切り替えたときに、
  カラムや既定の声に別のエンジンの ID が残っていたら、使わない(OS 標準なら「OS の既定」にする)。
- 空の ID は「OS の既定」。OS の既定の声が日本語とは限らないので、表示言語(日本語)の声を選ぶ。
  - Linux: `SET self LANGUAGE ja`。
  - Windows・Android: OS の既定の声の言語が一致すればそれ、しなければ一致する声の先頭。
  - macOS: `Kyoko` があればそれ、無ければ一致する声の先頭(一覧の先頭は、効果音寄りの声のことがある)。
- 一覧にあった声が無くなっていたら、OS の既定にする。
- Android は、ネットワークが要る声を一覧にも既定にも使わない(ノートの本文を外部のサーバーに送らないため)。
- Linux の一覧は、espeak-ng の派生の声(名前に `+` を含む。1 万件を超える)を除く。
- 声の ID の長さの上限は 64 から 200 に広げる。

## 話速と音量

| OS | 話速(設定値 `s` は 0.5〜2.0) |
|---|---|
| Windows | `SpeakingRate = s` |
| macOS | `-r = 180 × s`(`s = 1.0` では指定しない) |
| Android | `setSpeechRate(s)` |
| Linux | 上の `RATE` |

WAV を受け取る 3 つの OS は、16bit PCM の標本に音量を掛ける(1.0 より大きいときは飽和させる)。OS ごとの
音量の指定の範囲の違いを吸収する。16bit PCM でない WAV は、そのまま再生する。再生は、生成が終わってから始める
(断片に分けない)。先読みは、ほかのエンジンと同じ。

## 失敗と後始末

- OS の音声合成が使えない(speech-dispatcher が無い、声が無い など)ときは `SpeechOsUnavailable`、
  合成の失敗は `SpeechOsFailed` を返す。
- macOS・Android は、音声を一時ファイル(ユーザー専用の一時・キャッシュの場所)に書き、読んだら消す。
- Android の合成は途中で止められないので、停止した場合も生成は最後まで走り、結果を捨てる。30 秒で打ち切る。

## 本文の送り先

OS 標準の音声合成には、フォロワー限定などのノートの本文も渡る。

- Windows・macOS: OS の一覧にある声を使う。
- Android: 声が「ネットワークが要る」と申告していなければ使う。判定は、エンジンの申告に頼る。
- Linux: 出力モジュールは利用者の speech-dispatcher の設定で決まり、アプリからは、本文が外部に送られるかを
  判定できない。手引きに書く。

## 配布

- Linux のパッケージ(deb・rpm)の必須の依存には足さない。無ければ、画面にエラーを出す。
- AUR の 3 つの PKGBUILD は、`optdepends` に `speech-dispatcher` を足す。

## 設定と UI

- エンジンの選択に「OS 標準の音声合成」を足す。選ぶと、`list_os_speech_voices` で声の一覧を取る。先頭は「OS の既定の声」。
- カラムの声の選択も、同じ一覧を使う。
- Linux では、「音量は 100% より大きくできないこと」と「日本語には日本語に対応した出力モジュールが要ること」を
  エンジンの説明に出す。
- 設定は、これまでどおりエクスポートに含めない。

## テスト

- Rust: 偽の SSIP サーバー(Unix ソケット)で、送るコマンド・停止・エラー・声の一覧。ワーカーの「自分で鳴らす」経路の
  停止と打ち切り。`say` の一覧の読み取り、音量を掛ける処理、エンジンごとの声の ID の選び方。
- 実物の speech-dispatcher での確認(`#[ignore]`)。
- フロント(Vitest): 設定画面とカラムの声の一覧、エンジンを切り替えたときの声の ID。

## 非目標

- speech-dispatcher の output module の設定・導入の支援(日本語には openjtalk などのモジュールが要る。
  既定の espeak-ng は漢字を読めない。手引きに書く)。
- iOS。
- `SPEECHD_ADDRESS` の `inet_socket:`。

## 未確認

- Windows・macOS・Android の実機での動作(開発環境が Linux のみ。Windows・macOS は CI の `cargo check` まで、
  Android は CI のビルドまで)。
- `say` の `-r`(1 分あたりの語数)の、日本語の声での効き方。
