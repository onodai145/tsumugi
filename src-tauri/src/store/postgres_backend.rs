//! note cacheのPostgresBackend(Issue #115 Phase 2)。`sqlx::PgPool`を使い、
//! `NoteCacheBackend`トレイトの非同期メソッドをネイティブに(spawn_blockingなしで)実装する。
//! DDLは`sea-query`の`Table::create()`で書く。CRUD文は既存の`SqliteBackend`と同じ、
//! 手書きSQL文字列 + `$N`プレースホルダのバインド方式で書く(設計書「Global Constraints」参照)。

use crate::domain::{DbTls, DbTlsMode};
use crate::error::{Error, Result};
use sea_query::{ColumnDef, Index, IndexOrder, PostgresQueryBuilder, Table};
use sqlx::postgres::{PgConnectOptions, PgPoolOptions, PgSslMode};
use sqlx::Executor;

pub(crate) struct PostgresConnectParams {
    pub host: String,
    pub port: u16,
    pub database: String,
    pub user: String,
    pub password: String,
    pub tls: DbTls,
}

/// 設定の TLS モードを sqlx のモードに対応づける(Issue #540)。
pub(crate) fn pg_ssl_mode(mode: DbTlsMode) -> PgSslMode {
    match mode {
        DbTlsMode::Prefer => PgSslMode::Prefer,
        DbTlsMode::Require => PgSslMode::Require,
        DbTlsMode::VerifyCa => PgSslMode::VerifyCa,
        DbTlsMode::VerifyFull => PgSslMode::VerifyFull,
    }
}

pub(crate) struct PostgresBackend {
    pool: sqlx::PgPool,
}

impl PostgresBackend {
    /// Postgresへ接続する。TLSモードは設定(`params.tls`)で選ぶ。既定は`Prefer`(Issue #540)で、
    /// TLS未設定のLAN/ホームラボのDBへ繋げなくならないよう、既定は証明書を検証しない。
    /// 検証系のモード(`VerifyCa`/`VerifyFull`)では、OSのストアのCAに加えて`params.tls.ca_pem`を信頼する。
    /// `PgConnectOptions::new()`は`PGSSLROOTCERT`などの環境変数も読む。ユーザー自身が設定した
    /// CAが信頼に足されるだけなので、打ち消さない。
    pub(crate) async fn connect(params: &PostgresConnectParams) -> Result<Self> {
        let mut opts = PgConnectOptions::new()
            .host(&params.host)
            .port(params.port)
            .database(&params.database)
            .username(&params.user)
            .password(&params.password)
            .ssl_mode(pg_ssl_mode(params.tls.mode));
        // 検証系のモードのときだけ、OS の CA(Android のみ)+ 設定の CA を渡す(Issue #741)。
        if let Some(pem) = crate::os_ca::root_pem_for_connect(&params.tls).await {
            opts = opts.ssl_root_cert_from_pem(pem.into_bytes());
        }
        // 起動パス(`lib.rs::run()`内の`block_on`)からも呼ばれるため、sqlxの既定30秒だと
        // 到達不能/誤設定ホストでアプリの起動が最大30秒ブロックされうる。5秒に短縮する。
        let pool = PgPoolOptions::new()
            .max_connections(5)
            .acquire_timeout(std::time::Duration::from_secs(5))
            .connect_with(opts)
            .await
            .map_err(Error::from_db_connect)?;
        ensure_schema(&pool).await?;
        Ok(Self { pool })
    }

    #[cfg(test)]
    pub(crate) fn pool(&self) -> &sqlx::PgPool {
        &self.pool
    }
}

/// Issue #409: `"user".instance_*` を `instance` テーブルへ移す(一度きり)。
/// 旧 `instance_name` 列が残っていることを「未移行」のマーカーとして使う(PostgreSQLには
/// 「一度だけ実行」のマーカー機構が無いため)。コピーは競合時に何もしないので、再実行しても
/// 再受信した新しい値を旧列の値で潰さない。同一ホストで旧行の値が食い違う場合は列ごとの
/// MAX で1つに決める(次回の受信で自己修復される)。コピーとDROPは1トランザクション。
async fn migrate_instance_columns(pool: &sqlx::PgPool) -> Result<()> {
    let legacy: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM information_schema.columns
         WHERE table_schema = current_schema() AND table_name = 'user' AND column_name = 'instance_name'",
    )
    .fetch_one(pool)
    .await?;
    if legacy == 0 {
        return Ok(());
    }
    let mut tx = pool.begin().await?;
    sqlx::query(
        "INSERT INTO instance (host, name, icon_url, theme_color)
         SELECT host, MAX(instance_name), MAX(instance_icon_url), MAX(instance_theme_color)
         FROM \"user\"
         WHERE host IS NOT NULL
           AND (instance_name IS NOT NULL OR instance_icon_url IS NOT NULL OR instance_theme_color IS NOT NULL)
         GROUP BY host
         ON CONFLICT (host) DO NOTHING",
    )
    .execute(&mut *tx)
    .await?;
    sqlx::query(
        "ALTER TABLE \"user\"
         DROP COLUMN IF EXISTS instance_name,
         DROP COLUMN IF EXISTS instance_icon_url,
         DROP COLUMN IF EXISTS instance_theme_color",
    )
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(())
}

/// Issue #238: 単一ソース境界 `column_fetch_boundary` を `column_source_boundary`
/// (source_idx=0)へ移す(一度きり)。旧テーブルが残っていることを「未移行」のマーカーとして使う。
/// コピーは競合時に何もしないので、再実行しても移行後に更新された値を旧値で潰さない。
/// コピーとDROPは1トランザクション。
async fn migrate_fetch_boundary(pool: &sqlx::PgPool) -> Result<()> {
    let legacy: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM information_schema.tables
         WHERE table_schema = current_schema() AND table_name = 'column_fetch_boundary'",
    )
    .fetch_one(pool)
    .await?;
    if legacy == 0 {
        return Ok(());
    }
    let mut tx = pool.begin().await?;
    sqlx::query(
        "INSERT INTO column_source_boundary (column_id, source_idx, oldest_fetched_id)
         SELECT column_id, 0, oldest_fetched_id FROM column_fetch_boundary
         ON CONFLICT (column_id, source_idx) DO NOTHING",
    )
    .execute(&mut *tx)
    .await?;
    sqlx::query("DROP TABLE column_fetch_boundary")
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(())
}

/// キャッシュDBのテーブルをすべて作成する(`CREATE TABLE IF NOT EXISTS`相当、冪等)。
///
/// この関数内の`pool.execute(sqlx::AssertSqlSafe(..))`は全てsea-queryの`Table::create()`
/// `/Index::create()`ビルダーが生成したDDL文字列であり、外部入力・ユーザーデータは一切
/// 混入しない(列名/型/インデックス名はすべてソース中のリテラル)。sqlx 0.9の`SqlSafeStr`
/// が要求する監査は本コメントで満たす(sea-queryの出力は`String`であり
/// `&'static str`ではないためラップが必要)。
pub(crate) async fn ensure_schema(pool: &sqlx::PgPool) -> Result<()> {
    let note = Table::create()
        .table(NoteTable::Table)
        .if_not_exists()
        .col(ColumnDef::new(NoteTable::Id).text().primary_key())
        .col(
            ColumnDef::new(NoteTable::CreatedAt)
                .big_integer()
                .not_null(),
        )
        .col(ColumnDef::new(NoteTable::Text).text())
        .col(
            ColumnDef::new(NoteTable::TextLength)
                .big_integer()
                .not_null()
                .default(0),
        )
        .col(ColumnDef::new(NoteTable::Cw).text())
        .col(ColumnDef::new(NoteTable::Visibility).text().not_null())
        .col(
            ColumnDef::new(NoteTable::LocalOnly)
                .boolean()
                .not_null()
                .default(false),
        )
        .col(ColumnDef::new(NoteTable::UserId).text().not_null())
        .col(ColumnDef::new(NoteTable::ReplyId).text())
        .col(ColumnDef::new(NoteTable::ReplyUserId).text())
        .col(ColumnDef::new(NoteTable::RenoteId).text())
        .col(ColumnDef::new(NoteTable::ChannelId).text())
        .col(ColumnDef::new(NoteTable::Via).text())
        .col(ColumnDef::new(NoteTable::Lang).text())
        .col(
            ColumnDef::new(NoteTable::FilesCount)
                .big_integer()
                .not_null()
                .default(0),
        )
        // has_poll/has_link/is_pinned/is_renoted_by_me/is_favorited_by_meはSQLite版と同じ
        // 0/1のINTEGER規約に揃える(BOOLEANにすると`filter/sql.rs::bool_field`が発行する
        // `= 1`比較がPostgresでは`operator does not exist: boolean = integer`になるため。
        // `filter/sql.rs`自体は変更しない方針なのでDDL側をSQLiteの規約に合わせる)。
        .col(
            ColumnDef::new(NoteTable::HasPoll)
                .small_integer()
                .not_null()
                .default(0),
        )
        .col(
            ColumnDef::new(NoteTable::HasLink)
                .small_integer()
                .not_null()
                .default(0),
        )
        .col(
            ColumnDef::new(NoteTable::IsPinned)
                .small_integer()
                .not_null()
                .default(0),
        )
        .col(
            ColumnDef::new(NoteTable::ReactionCount)
                .big_integer()
                .not_null()
                .default(0),
        )
        .col(
            ColumnDef::new(NoteTable::RenoteCount)
                .big_integer()
                .not_null()
                .default(0),
        )
        .col(
            ColumnDef::new(NoteTable::ReplyCount)
                .big_integer()
                .not_null()
                .default(0),
        )
        .col(ColumnDef::new(NoteTable::MyReaction).text())
        .col(
            ColumnDef::new(NoteTable::IsRenotedByMe)
                .small_integer()
                .not_null()
                .default(0),
        )
        .col(
            ColumnDef::new(NoteTable::IsFavoritedByMe)
                .small_integer()
                .not_null()
                .default(0),
        )
        .col(ColumnDef::new(NoteTable::Payload).text().not_null())
        .build(PostgresQueryBuilder);
    pool.execute(sqlx::AssertSqlSafe(note)).await?;

    let idx_note_created = Index::create()
        .if_not_exists()
        .name("idx_note_created")
        .table(NoteTable::Table)
        .col(NoteTable::CreatedAt)
        .build(PostgresQueryBuilder);
    pool.execute(sqlx::AssertSqlSafe(idx_note_created)).await?;

    let idx_note_user = Index::create()
        .if_not_exists()
        .name("idx_note_user")
        .table(NoteTable::Table)
        .col(NoteTable::UserId)
        .build(PostgresQueryBuilder);
    pool.execute(sqlx::AssertSqlSafe(idx_note_user)).await?;

    let user = Table::create()
        .table(UserTable::Table)
        .if_not_exists()
        .col(ColumnDef::new(UserTable::Id).text().primary_key())
        .col(ColumnDef::new(UserTable::Username).text().not_null())
        .col(ColumnDef::new(UserTable::Host).text())
        .col(ColumnDef::new(UserTable::Name).text())
        .col(ColumnDef::new(UserTable::AvatarUrl).text())
        // is_bot/is_catも同じ理由(`bool_field`の`= 1`比較)でSMALLINTにする。
        .col(
            ColumnDef::new(UserTable::IsBot)
                .small_integer()
                .not_null()
                .default(0),
        )
        .col(
            ColumnDef::new(UserTable::IsCat)
                .small_integer()
                .not_null()
                .default(0),
        )
        .col(
            ColumnDef::new(UserTable::FollowersCount)
                .big_integer()
                .not_null()
                .default(0),
        )
        .col(
            ColumnDef::new(UserTable::FollowingCount)
                .big_integer()
                .not_null()
                .default(0),
        )
        .col(
            ColumnDef::new(UserTable::NotesCount)
                .big_integer()
                .not_null()
                .default(0),
        )
        .col(
            ColumnDef::new(UserTable::Emojis)
                .text()
                .not_null()
                .default("{}"),
        )
        .col(ColumnDef::new(UserTable::Bio).text())
        .col(ColumnDef::new(UserTable::BannerUrl).text())
        .col(ColumnDef::new(UserTable::AvatarBlurhash).text())
        .build(PostgresQueryBuilder);
    pool.execute(sqlx::AssertSqlSafe(user)).await?;
    // Issue #41: 猫耳表示の色抽出用。sea_query の CREATE TABLE IF NOT EXISTS は既存テーブルへの
    // 列追加を行わないため、`user` テーブルが既に存在する既存インストール向けに明示的な
    // ALTER TABLE ... ADD COLUMN IF NOT EXISTS を別途実行する(Postgres専用構文、冪等)。
    pool.execute("ALTER TABLE \"user\" ADD COLUMN IF NOT EXISTS avatar_blurhash TEXT")
        .await?;

    // Issue #409: インスタンス単位の表示情報。user.instance_* から移行する(旧列があるときだけ)。
    let instance = Table::create()
        .table(InstanceTable::Table)
        .if_not_exists()
        .col(ColumnDef::new(InstanceTable::Host).text().primary_key())
        .col(ColumnDef::new(InstanceTable::Name).text())
        .col(ColumnDef::new(InstanceTable::IconUrl).text())
        .col(ColumnDef::new(InstanceTable::ThemeColor).text())
        .build(PostgresQueryBuilder);
    pool.execute(sqlx::AssertSqlSafe(instance)).await?;
    migrate_instance_columns(pool).await?;

    let note_reaction = Table::create()
        .table(NoteReactionTable::Table)
        .if_not_exists()
        .col(ColumnDef::new(NoteReactionTable::NoteId).text())
        .col(ColumnDef::new(NoteReactionTable::EmojiKey).text())
        .col(ColumnDef::new(NoteReactionTable::Count).big_integer())
        .build(PostgresQueryBuilder);
    pool.execute(sqlx::AssertSqlSafe(note_reaction)).await?;

    let note_tag = Table::create()
        .table(NoteTagTable::Table)
        .if_not_exists()
        .col(ColumnDef::new(NoteTagTable::NoteId).text())
        .col(ColumnDef::new(NoteTagTable::Tag).text())
        .build(PostgresQueryBuilder);
    pool.execute(sqlx::AssertSqlSafe(note_tag)).await?;

    let note_mention = Table::create()
        .table(NoteMentionTable::Table)
        .if_not_exists()
        .col(ColumnDef::new(NoteMentionTable::NoteId).text())
        .col(ColumnDef::new(NoteMentionTable::UserId).text())
        .build(PostgresQueryBuilder);
    pool.execute(sqlx::AssertSqlSafe(note_mention)).await?;

    let note_emoji = Table::create()
        .table(NoteEmojiTable::Table)
        .if_not_exists()
        .col(ColumnDef::new(NoteEmojiTable::NoteId).text())
        .col(ColumnDef::new(NoteEmojiTable::Emoji).text())
        .build(PostgresQueryBuilder);
    pool.execute(sqlx::AssertSqlSafe(note_emoji)).await?;

    let note_file = Table::create()
        .table(NoteFileTable::Table)
        .if_not_exists()
        .col(ColumnDef::new(NoteFileTable::NoteId).text())
        .col(ColumnDef::new(NoteFileTable::MimeType).text())
        .col(ColumnDef::new(NoteFileTable::MimeCategory).text())
        // is_sensitiveも同じ理由(`bool_field`の`f.is_sensitive=1`比較)でSMALLINTにする。
        .col(ColumnDef::new(NoteFileTable::IsSensitive).small_integer())
        .build(PostgresQueryBuilder);
    pool.execute(sqlx::AssertSqlSafe(note_file)).await?;

    let idx_nr_note = Index::create()
        .if_not_exists()
        .name("idx_nr_note")
        .table(NoteReactionTable::Table)
        .col(NoteReactionTable::NoteId)
        .build(PostgresQueryBuilder);
    pool.execute(sqlx::AssertSqlSafe(idx_nr_note)).await?;

    let idx_nt_note = Index::create()
        .if_not_exists()
        .name("idx_nt_note")
        .table(NoteTagTable::Table)
        .col(NoteTagTable::NoteId)
        .build(PostgresQueryBuilder);
    pool.execute(sqlx::AssertSqlSafe(idx_nt_note)).await?;

    let idx_nm_note = Index::create()
        .if_not_exists()
        .name("idx_nm_note")
        .table(NoteMentionTable::Table)
        .col(NoteMentionTable::NoteId)
        .build(PostgresQueryBuilder);
    pool.execute(sqlx::AssertSqlSafe(idx_nm_note)).await?;

    let idx_ne_note = Index::create()
        .if_not_exists()
        .name("idx_ne_note")
        .table(NoteEmojiTable::Table)
        .col(NoteEmojiTable::NoteId)
        .build(PostgresQueryBuilder);
    pool.execute(sqlx::AssertSqlSafe(idx_ne_note)).await?;

    let idx_nf_note = Index::create()
        .if_not_exists()
        .name("idx_nf_note")
        .table(NoteFileTable::Table)
        .col(NoteFileTable::NoteId)
        .build(PostgresQueryBuilder);
    pool.execute(sqlx::AssertSqlSafe(idx_nf_note)).await?;

    let idx_nr_unique = Index::create()
        .if_not_exists()
        .unique()
        .name("idx_nr_unique")
        .table(NoteReactionTable::Table)
        .col(NoteReactionTable::NoteId)
        .col(NoteReactionTable::EmojiKey)
        .build(PostgresQueryBuilder);
    pool.execute(sqlx::AssertSqlSafe(idx_nr_unique)).await?;

    let idx_nt_unique = Index::create()
        .if_not_exists()
        .unique()
        .name("idx_nt_unique")
        .table(NoteTagTable::Table)
        .col(NoteTagTable::NoteId)
        .col(NoteTagTable::Tag)
        .build(PostgresQueryBuilder);
    pool.execute(sqlx::AssertSqlSafe(idx_nt_unique)).await?;

    let idx_nm_unique = Index::create()
        .if_not_exists()
        .unique()
        .name("idx_nm_unique")
        .table(NoteMentionTable::Table)
        .col(NoteMentionTable::NoteId)
        .col(NoteMentionTable::UserId)
        .build(PostgresQueryBuilder);
    pool.execute(sqlx::AssertSqlSafe(idx_nm_unique)).await?;

    let idx_ne_unique = Index::create()
        .if_not_exists()
        .unique()
        .name("idx_ne_unique")
        .table(NoteEmojiTable::Table)
        .col(NoteEmojiTable::NoteId)
        .col(NoteEmojiTable::Emoji)
        .build(PostgresQueryBuilder);
    pool.execute(sqlx::AssertSqlSafe(idx_ne_unique)).await?;

    let idx_nf_unique = Index::create()
        .if_not_exists()
        .unique()
        .name("idx_nf_unique")
        .table(NoteFileTable::Table)
        .col(NoteFileTable::NoteId)
        .col(NoteFileTable::MimeType)
        .col(NoteFileTable::MimeCategory)
        .col(NoteFileTable::IsSensitive)
        .build(PostgresQueryBuilder);
    pool.execute(sqlx::AssertSqlSafe(idx_nf_unique)).await?;

    let column_note = Table::create()
        .table(ColumnNoteTable::Table)
        .if_not_exists()
        .col(ColumnDef::new(ColumnNoteTable::ColumnId).text().not_null())
        .col(ColumnDef::new(ColumnNoteTable::NoteId).text().not_null())
        .col(
            ColumnDef::new(ColumnNoteTable::ReceivedAt)
                .big_integer()
                .not_null(),
        )
        .col(
            ColumnDef::new(ColumnNoteTable::CreatedAt)
                .big_integer()
                .not_null()
                .default(0),
        )
        .primary_key(
            Index::create()
                .col(ColumnNoteTable::ColumnId)
                .col(ColumnNoteTable::NoteId),
        )
        .build(PostgresQueryBuilder);
    pool.execute(sqlx::AssertSqlSafe(column_note)).await?;

    let idx_cn_column = Index::create()
        .if_not_exists()
        .name("idx_cn_column")
        .table(ColumnNoteTable::Table)
        .col(ColumnNoteTable::ColumnId)
        .build(PostgresQueryBuilder);
    pool.execute(sqlx::AssertSqlSafe(idx_cn_column)).await?;

    let idx_cn_column_created = Index::create()
        .if_not_exists()
        .name("idx_cn_column_created")
        .table(ColumnNoteTable::Table)
        .col(ColumnNoteTable::ColumnId)
        .col((ColumnNoteTable::CreatedAt, IndexOrder::Desc))
        .col((ColumnNoteTable::NoteId, IndexOrder::Desc))
        .build(PostgresQueryBuilder);
    pool.execute(sqlx::AssertSqlSafe(idx_cn_column_created))
        .await?;

    let note_account = Table::create()
        .table(NoteAccountTable::Table)
        .if_not_exists()
        .col(
            ColumnDef::new(NoteAccountTable::AccountId)
                .text()
                .not_null(),
        )
        .col(ColumnDef::new(NoteAccountTable::NoteId).text().not_null())
        .primary_key(
            Index::create()
                .col(NoteAccountTable::AccountId)
                .col(NoteAccountTable::NoteId),
        )
        .build(PostgresQueryBuilder);
    pool.execute(sqlx::AssertSqlSafe(note_account)).await?;

    let idx_na_note = Index::create()
        .if_not_exists()
        .name("idx_na_note")
        .table(NoteAccountTable::Table)
        .col(NoteAccountTable::NoteId)
        .build(PostgresQueryBuilder);
    pool.execute(sqlx::AssertSqlSafe(idx_na_note)).await?;

    let column_source_boundary = Table::create()
        .table(ColumnSourceBoundaryTable::Table)
        .if_not_exists()
        .col(
            ColumnDef::new(ColumnSourceBoundaryTable::ColumnId)
                .text()
                .not_null(),
        )
        .col(
            ColumnDef::new(ColumnSourceBoundaryTable::SourceIdx)
                .integer()
                .not_null(),
        )
        .col(
            ColumnDef::new(ColumnSourceBoundaryTable::OldestFetchedId)
                .text()
                .not_null(),
        )
        .primary_key(
            Index::create()
                .col(ColumnSourceBoundaryTable::ColumnId)
                .col(ColumnSourceBoundaryTable::SourceIdx),
        )
        .build(PostgresQueryBuilder);
    pool.execute(sqlx::AssertSqlSafe(column_source_boundary))
        .await?;

    migrate_fetch_boundary(pool).await?;

    Ok(())
}

#[derive(sea_query::Iden)]
enum NoteTable {
    #[iden = "note"]
    Table,
    Id,
    CreatedAt,
    Text,
    TextLength,
    Cw,
    Visibility,
    LocalOnly,
    UserId,
    ReplyId,
    ReplyUserId,
    RenoteId,
    ChannelId,
    Via,
    Lang,
    FilesCount,
    HasPoll,
    HasLink,
    IsPinned,
    ReactionCount,
    RenoteCount,
    ReplyCount,
    MyReaction,
    IsRenotedByMe,
    IsFavoritedByMe,
    Payload,
}

#[derive(sea_query::Iden)]
enum UserTable {
    #[iden = "user"]
    Table,
    Id,
    Username,
    Host,
    Name,
    AvatarUrl,
    IsBot,
    IsCat,
    FollowersCount,
    FollowingCount,
    NotesCount,
    Emojis,
    Bio,
    BannerUrl,
    AvatarBlurhash,
}

#[derive(sea_query::Iden)]
enum InstanceTable {
    #[iden = "instance"]
    Table,
    Host,
    Name,
    IconUrl,
    ThemeColor,
}

#[derive(sea_query::Iden)]
enum NoteReactionTable {
    #[iden = "note_reaction"]
    Table,
    NoteId,
    EmojiKey,
    Count,
}

#[derive(sea_query::Iden)]
enum NoteTagTable {
    #[iden = "note_tag"]
    Table,
    NoteId,
    Tag,
}

#[derive(sea_query::Iden)]
enum NoteMentionTable {
    #[iden = "note_mention"]
    Table,
    NoteId,
    UserId,
}

#[derive(sea_query::Iden)]
enum NoteEmojiTable {
    #[iden = "note_emoji"]
    Table,
    NoteId,
    Emoji,
}

#[derive(sea_query::Iden)]
enum NoteFileTable {
    #[iden = "note_file"]
    Table,
    NoteId,
    MimeType,
    MimeCategory,
    IsSensitive,
}

#[derive(sea_query::Iden)]
enum ColumnNoteTable {
    #[iden = "column_note"]
    Table,
    ColumnId,
    NoteId,
    ReceivedAt,
    CreatedAt,
}

#[derive(sea_query::Iden)]
enum NoteAccountTable {
    #[iden = "note_account"]
    Table,
    AccountId,
    NoteId,
}

#[derive(sea_query::Iden)]
enum ColumnSourceBoundaryTable {
    #[iden = "column_source_boundary"]
    Table,
    ColumnId,
    SourceIdx,
    OldestFetchedId,
}

use crate::domain::Note;
use crate::store::note_cache::NoteCacheBackend;

fn visibility_str(v: crate::domain::Visibility) -> &'static str {
    use crate::domain::Visibility::*;
    match v {
        Public => "public",
        Home => "home",
        Followers => "followers",
        Specified => "specified",
    }
}

fn mime_category(mime: &str) -> &str {
    mime.split('/').next().unwrap_or("other")
}

fn has_url(text: &str) -> bool {
    text.contains("http://") || text.contains("https://")
}

/// noteが参照するuserをすべてupsertする。プールの別コネクションを都度取得して
/// 即座に返却するため、呼び出し元がトランザクションを保持している間に呼んでは
/// ならない — コネクションプールのサイズが小さい場合、トランザクション用の
/// コネクションを保持したまま追加のコネクションを要求するとデッドロック
/// (もしくはacquireタイムアウト)を招く。必ずトランザクション開始前に呼ぶこと。
async fn upsert_note_users(pool: &sqlx::PgPool, n: &Note) -> Result<()> {
    // note行より先にuserをupsertする(SQLite版と同じ理由: user行が無いnote行が
    // 永久に読めなくなる事態を避ける)。
    for user in crate::store::user_ref::collect_users(n) {
        crate::store::postgres_user_ref::upsert_user(pool, user).await?;
    }
    Ok(())
}

/// `note`行 + 側テーブル(reaction/tag/mention/emoji/file)をUPSERTする。
/// `store/note_cache.rs::upsert_note`(SQLite版)と等価。呼び出し元が開始した
/// トランザクション`tx`の中で実行する(コミットは呼び出し元の責務)。
/// user upsertはこの関数に含まれない — 呼び出し元が`upsert_note_users`を
/// トランザクション開始前に済ませておくこと(`upsert_note_users`のdocコメント参照)。
async fn upsert_note_tx(tx: &mut sqlx::PgTransaction<'_>, n: &Note) -> Result<()> {
    let mut payload_value = serde_json::to_value(n)?;
    crate::store::user_ref::stub_user_refs(&mut payload_value);
    let payload = serde_json::to_string(&payload_value)?;
    let text_length = n.text.as_deref().map(|t| t.chars().count()).unwrap_or(0) as i64;
    let has_link = n.text.as_deref().map(has_url).unwrap_or(false);

    sqlx::query(
        "INSERT INTO note (
            id, created_at, text, text_length, cw, visibility, local_only, user_id,
            reply_id, reply_user_id, renote_id, channel_id, via, lang,
            files_count, has_poll, has_link, is_pinned,
            reaction_count, renote_count, reply_count, my_reaction,
            is_renoted_by_me, is_favorited_by_me, payload
        ) VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13,$14,$15,$16,$17,$18,$19,$20,$21,$22,$23,$24,$25)
        ON CONFLICT (id) DO UPDATE SET
            created_at = excluded.created_at, text = excluded.text, text_length = excluded.text_length,
            cw = excluded.cw, visibility = excluded.visibility, local_only = excluded.local_only,
            user_id = excluded.user_id, reply_id = excluded.reply_id, reply_user_id = excluded.reply_user_id,
            renote_id = excluded.renote_id, channel_id = excluded.channel_id, via = excluded.via,
            lang = excluded.lang, files_count = excluded.files_count, has_poll = excluded.has_poll,
            has_link = excluded.has_link, is_pinned = excluded.is_pinned,
            reaction_count = excluded.reaction_count, renote_count = excluded.renote_count,
            reply_count = excluded.reply_count, my_reaction = excluded.my_reaction,
            is_renoted_by_me = excluded.is_renoted_by_me, is_favorited_by_me = excluded.is_favorited_by_me,
            payload = excluded.payload",
    )
    .bind(&n.id)
    .bind(n.created_at)
    .bind(&n.text)
    .bind(text_length)
    .bind(&n.cw)
    .bind(visibility_str(n.visibility))
    .bind(n.local_only)
    .bind(&n.user.id)
    .bind(&n.reply_id)
    .bind(&n.reply_user_id)
    .bind(&n.renote_id)
    .bind(&n.channel_id)
    .bind(&n.via)
    .bind(&n.lang)
    .bind(n.files.len() as i64)
    .bind(n.poll.is_some() as i16)
    .bind(has_link as i16)
    .bind(n.is_pinned as i16)
    .bind(n.reaction_count as i64)
    .bind(n.renote_count as i64)
    .bind(n.reply_count as i64)
    .bind(&n.my_reaction)
    .bind(n.is_renoted_by_me as i16)
    .bind(n.is_favorited_by_me as i16)
    .bind(&payload)
    .execute(&mut **tx)
    .await?;

    for (emoji, count) in &n.reactions {
        sqlx::query(
            "INSERT INTO note_reaction (note_id, emoji_key, count) VALUES ($1,$2,$3)
             ON CONFLICT (note_id, emoji_key) DO UPDATE SET count = excluded.count",
        )
        .bind(&n.id)
        .bind(emoji)
        .bind(*count as i64)
        .execute(&mut **tx)
        .await?;
    }
    for tag in &n.tags {
        sqlx::query(
            "INSERT INTO note_tag (note_id, tag) VALUES ($1,$2) ON CONFLICT (note_id, tag) DO NOTHING",
        )
        .bind(&n.id)
        .bind(tag)
        .execute(&mut **tx)
        .await?;
    }
    for uid in &n.mentions {
        sqlx::query(
            "INSERT INTO note_mention (note_id, user_id) VALUES ($1,$2) ON CONFLICT (note_id, user_id) DO NOTHING",
        )
        .bind(&n.id)
        .bind(uid)
        .execute(&mut **tx)
        .await?;
    }
    for e in n.emojis.keys() {
        sqlx::query(
            "INSERT INTO note_emoji (note_id, emoji) VALUES ($1,$2) ON CONFLICT (note_id, emoji) DO NOTHING",
        )
        .bind(&n.id)
        .bind(e)
        .execute(&mut **tx)
        .await?;
    }
    for f in &n.files {
        sqlx::query(
            "INSERT INTO note_file (note_id, mime_type, mime_category, is_sensitive) VALUES ($1,$2,$3,$4)
             ON CONFLICT (note_id, mime_type, mime_category, is_sensitive) DO NOTHING",
        )
        .bind(&n.id)
        .bind(&f.mime_type)
        .bind(mime_category(&f.mime_type))
        .bind(f.is_sensitive as i16)
        .execute(&mut **tx)
        .await?;
    }

    // 旧行の掃除(SQLiteのjson_eachの代わりにPostgresは`= ANY($N)`配列バインドを使う)。
    let reaction_keys: Vec<&String> = n.reactions.keys().collect();
    sqlx::query("DELETE FROM note_reaction WHERE note_id = $1 AND NOT (emoji_key = ANY($2))")
        .bind(&n.id)
        .bind(&reaction_keys)
        .execute(&mut **tx)
        .await?;
    sqlx::query("DELETE FROM note_tag WHERE note_id = $1 AND NOT (tag = ANY($2))")
        .bind(&n.id)
        .bind(&n.tags)
        .execute(&mut **tx)
        .await?;
    sqlx::query("DELETE FROM note_mention WHERE note_id = $1 AND NOT (user_id = ANY($2))")
        .bind(&n.id)
        .bind(&n.mentions)
        .execute(&mut **tx)
        .await?;
    let emoji_keys: Vec<&String> = n.emojis.keys().collect();
    sqlx::query("DELETE FROM note_emoji WHERE note_id = $1 AND NOT (emoji = ANY($2))")
        .bind(&n.id)
        .bind(&emoji_keys)
        .execute(&mut **tx)
        .await?;
    // note_fileは複合キーで`= ANY`が使えないため、SQLite版(rowidベース)と同様に
    // 既存行を取得してRust側で差分判定し、現存しないキーの組だけ個別にDELETEする。
    let current_file_keys: std::collections::HashSet<(String, String, bool)> = n
        .files
        .iter()
        .map(|f| {
            (
                f.mime_type.clone(),
                mime_category(&f.mime_type).to_string(),
                f.is_sensitive,
            )
        })
        .collect();
    let existing_files: Vec<(String, String, i16)> = sqlx::query_as(
        "SELECT mime_type, mime_category, is_sensitive FROM note_file WHERE note_id = $1",
    )
    .bind(&n.id)
    .fetch_all(&mut **tx)
    .await?;
    for (mime_type, mime_category_val, is_sensitive) in existing_files {
        let is_sensitive_bool = is_sensitive != 0;
        let key = (
            mime_type.clone(),
            mime_category_val.clone(),
            is_sensitive_bool,
        );
        if !current_file_keys.contains(&key) {
            sqlx::query(
                "DELETE FROM note_file WHERE note_id = $1 AND mime_type = $2 AND mime_category = $3 AND is_sensitive = $4",
            )
            .bind(&n.id)
            .bind(&mime_type)
            .bind(&mime_category_val)
            .bind(is_sensitive)
            .execute(&mut **tx)
            .await?;
        }
    }

    Ok(())
}

/// 単発呼び出し用の薄いラッパー(既存の呼び出し箇所、例: `update_note`向け)。
/// user upsert(トランザクション外)→1トランザクションを開始し`upsert_note_tx`を
/// 呼んでコミットする、の順で行う。
async fn upsert_note(pool: &sqlx::PgPool, n: &Note) -> Result<()> {
    upsert_note_users(pool, n).await?;
    let mut tx = pool.begin().await?;
    upsert_note_tx(&mut tx, n).await?;
    tx.commit().await?;
    Ok(())
}

async fn self_heal_node(pool: &sqlx::PgPool, node: &mut serde_json::Value) -> Result<bool> {
    let mut changed = false;
    if let Some(user_value) = node.get("user").cloned() {
        if crate::store::user_ref::is_legacy_full_user(&user_value) {
            if let Ok(user) = serde_json::from_value::<crate::domain::User>(user_value.clone()) {
                crate::store::postgres_user_ref::fill_user_from_snapshot(pool, &user).await?;
                if let Some(id) = user_value.get("id").cloned() {
                    node["user"] = serde_json::json!({ "id": id });
                    changed = true;
                }
            }
        }
    }
    if node.get("renote").map(|r| r.is_object()).unwrap_or(false) {
        changed |= Box::pin(self_heal_node(pool, &mut node["renote"])).await?;
    }
    if node.get("reply").map(|r| r.is_object()).unwrap_or(false) {
        changed |= Box::pin(self_heal_node(pool, &mut node["reply"])).await?;
    }
    Ok(changed)
}

async fn self_heal_legacy_row(
    pool: &sqlx::PgPool,
    note_id: &str,
    value: &mut serde_json::Value,
) -> Result<()> {
    let changed = self_heal_node(pool, value).await?;
    if changed {
        let new_payload = serde_json::to_string(value)?;
        sqlx::query("UPDATE note SET payload = $1 WHERE id = $2")
            .bind(new_payload)
            .bind(note_id)
            .execute(pool)
            .await?;
    }
    Ok(())
}

async fn resolve_payload_rows(
    pool: &sqlx::PgPool,
    rows: Vec<(String, String)>,
) -> Result<Vec<Note>> {
    let mut values: Vec<(String, serde_json::Value)> = Vec::with_capacity(rows.len());
    for (id, payload) in rows {
        match serde_json::from_str::<serde_json::Value>(&payload) {
            Ok(mut v) => {
                if crate::store::user_ref::has_legacy_full_user(&v) {
                    self_heal_legacy_row(pool, &id, &mut v).await?;
                }
                values.push((id, v));
            }
            Err(e) => log::warn!("skipping note cache row {id} with unparsable payload: {e}"),
        }
    }

    let mut ids = Vec::new();
    for (_, v) in &values {
        crate::store::user_ref::collect_user_id_refs(v, &mut ids);
    }
    ids.sort();
    ids.dedup();
    let users = crate::store::postgres_user_ref::fetch_users_by_ids(pool, &ids).await?;

    let mut out = Vec::with_capacity(values.len());
    for (id, mut v) in values {
        if !crate::store::user_ref::hydrate_user_refs(&mut v, &users) {
            log::warn!("skipping note cache row {id}: referenced user not found in user table");
            continue;
        }
        match serde_json::from_value::<Note>(v) {
            Ok(note) => out.push(note),
            Err(e) => log::warn!("skipping note cache row {id} with undeserializable payload: {e}"),
        }
    }
    Ok(out)
}

#[async_trait::async_trait]
impl NoteCacheBackend for PostgresBackend {
    async fn cache_notes(&self, column_id: &str, notes: &[Note]) -> Result<()> {
        if notes.is_empty() {
            return Ok(());
        }
        let now = crate::store::note_cache::now_epoch();
        // userのupsertはすべてトランザクション開始前に行う(`upsert_note_users`のdoc
        // コメント参照 — トランザクション保持中にプールから別コネクションを取得すると
        // プールが小さい場合にデッドロック/acquireタイムアウトを招くため)。
        for n in notes {
            upsert_note_users(&self.pool, n).await?;
        }
        let mut tx = self.pool.begin().await?;
        for n in notes {
            upsert_note_tx(&mut tx, n).await?;
            sqlx::query(
                "INSERT INTO column_note (column_id, note_id, received_at, created_at) VALUES ($1,$2,$3,$4)
                 ON CONFLICT DO NOTHING",
            )
            .bind(column_id)
            .bind(&n.id)
            .bind(now)
            .bind(n.created_at)
            .execute(&mut *tx)
            .await?;
        }
        tx.commit().await?;
        Ok(())
    }

    async fn cache_note(&self, column_id: &str, note: &Note) -> Result<()> {
        self.cache_notes(column_id, std::slice::from_ref(note))
            .await
    }

    async fn load_cached(&self, column_id: &str, limit: u32) -> Result<Vec<Note>> {
        let rows: Vec<(String, String)> = sqlx::query_as(
            "SELECT n.id, n.payload FROM column_note cn
             JOIN note n ON n.id = cn.note_id
             WHERE cn.column_id = $1
             ORDER BY cn.created_at DESC, cn.note_id DESC
             LIMIT $2",
        )
        .bind(column_id)
        .bind(limit as i64)
        .fetch_all(&self.pool)
        .await?;
        resolve_payload_rows(&self.pool, rows).await
    }

    async fn load_cached_before(
        &self,
        column_id: &str,
        until_id: &str,
        limit: u32,
    ) -> Result<Vec<Note>> {
        // `note_id < $2`はPostgresのデフォルトのテキスト照合順序(collation)がSQLiteの
        // バイナリバイト比較と一致していることに依存している。MisskeyのID(base36/aidx系、
        // 小文字英数字)では両者は現状一致するため今日的には問題ないが、ID体系が将来
        // 変わった場合は要再検証。
        let rows: Vec<(String, String)> = sqlx::query_as(
            "SELECT n.id, n.payload FROM column_note cn
             JOIN note n ON n.id = cn.note_id
             WHERE cn.column_id = $1 AND cn.note_id < $2
             ORDER BY cn.note_id DESC
             LIMIT $3",
        )
        .bind(column_id)
        .bind(until_id)
        .bind(limit as i64)
        .fetch_all(&self.pool)
        .await?;
        let mut out = resolve_payload_rows(&self.pool, rows).await?;
        out.sort_by(|a, b| {
            b.created_at
                .cmp(&a.created_at)
                .then_with(|| b.id.cmp(&a.id))
        });
        Ok(out)
    }

    async fn get_note(&self, note_id: &str) -> Result<Option<Note>> {
        let row: Option<(String, String)> =
            sqlx::query_as("SELECT id, payload FROM note WHERE id = $1")
                .bind(note_id)
                .fetch_optional(&self.pool)
                .await?;
        Ok(match row {
            Some(r) => resolve_payload_rows(&self.pool, vec![r])
                .await?
                .into_iter()
                .next(),
            None => None,
        })
    }

    async fn update_note(&self, note: &Note) -> Result<()> {
        upsert_note(&self.pool, note).await
    }

    async fn clear_column_notes(&self, column_id: &str) -> Result<()> {
        sqlx::query("DELETE FROM column_note WHERE column_id = $1")
            .bind(column_id)
            .execute(&self.pool)
            .await?;
        sqlx::query("DELETE FROM column_source_boundary WHERE column_id = $1")
            .bind(column_id)
            .execute(&self.pool)
            .await?;
        Ok(())
    }

    async fn record_note_accounts(&self, account_id: &str, note_ids: &[String]) -> Result<()> {
        if note_ids.is_empty() {
            return Ok(());
        }
        // note に存在する ID だけを記録する(prune 済みのノートで孤児行を作らない)。
        sqlx::query(
            "INSERT INTO note_account (account_id, note_id) SELECT $1, id FROM note WHERE id = ANY($2)
             ON CONFLICT DO NOTHING",
        )
        .bind(account_id)
        .bind(note_ids)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    async fn backfill_note_accounts(&self, account_id: &str, column_id: &str) -> Result<()> {
        sqlx::query(
            "INSERT INTO note_account (account_id, note_id)
             SELECT $1, cn.note_id FROM column_note cn JOIN note n ON n.id = cn.note_id WHERE cn.column_id = $2
             ON CONFLICT DO NOTHING",
        )
        .bind(account_id)
        .bind(column_id)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    async fn forget_account_notes(&self, account_id: &str) -> Result<()> {
        sqlx::query("DELETE FROM note_account WHERE account_id = $1")
            .bind(account_id)
            .execute(&self.pool)
            .await?;
        Ok(())
    }

    async fn account_has_note(&self, account_id: &str, note_id: &str) -> Result<bool> {
        let (found,): (bool,) = sqlx::query_as(
            "SELECT EXISTS(SELECT 1 FROM note_account WHERE account_id = $1 AND note_id = $2)",
        )
        .bind(account_id)
        .bind(note_id)
        .fetch_one(&self.pool)
        .await?;
        Ok(found)
    }

    async fn note_account_is_empty(&self) -> Result<bool> {
        let (any,): (bool,) = sqlx::query_as("SELECT EXISTS(SELECT 1 FROM note_account)")
            .fetch_one(&self.pool)
            .await?;
        Ok(!any)
    }

    async fn get_fetch_boundaries(&self, column_id: &str) -> Result<Vec<(u32, String)>> {
        let rows: Vec<(i32, String)> = sqlx::query_as(
            "SELECT source_idx, oldest_fetched_id FROM column_source_boundary
             WHERE column_id = $1 ORDER BY source_idx",
        )
        .bind(column_id)
        .fetch_all(&self.pool)
        .await?;
        Ok(rows.into_iter().map(|(i, b)| (i as u32, b)).collect())
    }

    async fn replace_fetch_boundaries(
        &self,
        column_id: &str,
        entries: &[(u32, String)],
    ) -> Result<()> {
        let mut tx = self.pool.begin().await?;
        sqlx::query("DELETE FROM column_source_boundary WHERE column_id = $1")
            .bind(column_id)
            .execute(&mut *tx)
            .await?;
        for (idx, id) in entries {
            sqlx::query(
                "INSERT INTO column_source_boundary (column_id, source_idx, oldest_fetched_id) VALUES ($1,$2,$3)",
            )
            .bind(column_id)
            .bind(*idx as i32)
            .bind(id)
            .execute(&mut *tx)
            .await?;
        }
        tx.commit().await?;
        Ok(())
    }

    async fn extend_fetch_boundaries(
        &self,
        column_id: &str,
        entries: &[(u32, String)],
    ) -> Result<()> {
        if entries.is_empty() {
            return Ok(());
        }
        // LEAST(...)による大小比較も、load_cached_beforeと同様Postgresのデフォルトテキスト
        // 照合順序がSQLiteのバイナリバイト比較と一致することに依存している。
        let mut tx = self.pool.begin().await?;
        for (idx, id) in entries {
            sqlx::query(
                "INSERT INTO column_source_boundary (column_id, source_idx, oldest_fetched_id) VALUES ($1,$2,$3)
                 ON CONFLICT (column_id, source_idx) DO UPDATE SET
                    oldest_fetched_id = LEAST(column_source_boundary.oldest_fetched_id, excluded.oldest_fetched_id)",
            )
            .bind(column_id)
            .bind(*idx as i32)
            .bind(id)
            .execute(&mut *tx)
            .await?;
        }
        tx.commit().await?;
        Ok(())
    }

    async fn clear_all_fetch_boundaries(&self) -> Result<()> {
        sqlx::query("DELETE FROM column_source_boundary")
            .execute(&self.pool)
            .await?;
        Ok(())
    }

    async fn note_count(&self) -> Result<i32> {
        let (count,): (i64,) = sqlx::query_as("SELECT COUNT(*) FROM note")
            .fetch_one(&self.pool)
            .await?;
        Ok(count as i32)
    }

    async fn notes_since(&self, since_epoch_secs: i32) -> Result<i32> {
        let (count,): (i64,) = sqlx::query_as("SELECT COUNT(*) FROM note WHERE created_at >= $1")
            .bind(since_epoch_secs as i64)
            .fetch_one(&self.pool)
            .await?;
        Ok(count as i32)
    }

    async fn prune(&self, keep: i32, max_age_days: i32, max_size_mb: i32) -> Result<usize> {
        prune_impl(&self.pool, keep, max_age_days, max_size_mb).await
    }

    async fn search_cache(
        &self,
        where_sql: &crate::filter::sql::SqlWhere,
        until_id: Option<&str>,
        limit: u32,
    ) -> Result<Vec<Note>> {
        search_cache_impl(&self.pool, where_sql, until_id, limit).await
    }
}

/// SQLite版`delete_matching`と等価だが、TEMP TABLEを使わずRust側で対象IDを
/// `Vec<String>`として確定してから`= ANY($1)`でDELETEする(プールの別コネクションに
/// 割り当てられてもTEMP TABLEが「無い」扱いになる問題を回避するため。Global Constraints参照)。
/// `tx`は呼び出し元が開始したトランザクション。
async fn delete_matching_ids(tx: &mut sqlx::PgTransaction<'_>, ids: &[String]) -> Result<i64> {
    if ids.is_empty() {
        return Ok(0);
    }
    let deleted = sqlx::query("DELETE FROM note WHERE id = ANY($1)")
        .bind(ids)
        .execute(&mut **tx)
        .await?
        .rows_affected() as i64;

    let affected_columns: Vec<(String,)> =
        sqlx::query_as("SELECT DISTINCT column_id FROM column_note WHERE note_id = ANY($1)")
            .bind(ids)
            .fetch_all(&mut **tx)
            .await?;
    // MIN/MAX(note_id)による大小比較も、上のload_cached_beforeと同様Postgresのデフォルト
    // テキスト照合順序がSQLiteのバイナリバイト比較と一致することに依存している。
    let max_deleted_rows: Vec<(String, String)> = sqlx::query_as(
        "SELECT column_id, MAX(note_id) FROM column_note WHERE note_id = ANY($1) GROUP BY column_id",
    )
    .bind(ids)
    .fetch_all(&mut **tx)
    .await?;
    let max_deleted_by_column: std::collections::HashMap<String, String> =
        max_deleted_rows.into_iter().collect();

    // `table`はソース中に直書きした固定リストのみを走査し、`ids`は`.bind()`経由でのみ渡す
    // ため、`sqlx::AssertSqlSafe`でのラップは安全(監査済み)。
    for table in [
        "column_note",
        "note_account",
        "note_reaction",
        "note_tag",
        "note_mention",
        "note_emoji",
        "note_file",
    ] {
        sqlx::query(sqlx::AssertSqlSafe(format!(
            "DELETE FROM {table} WHERE note_id = ANY($1)"
        )))
        .bind(ids)
        .execute(&mut **tx)
        .await?;
    }

    for (column_id,) in &affected_columns {
        let survivor: Option<(String,)> = sqlx::query_as(
            "SELECT note_id FROM column_note WHERE column_id = $1 ORDER BY note_id ASC LIMIT 1",
        )
        .bind(column_id)
        .fetch_optional(&mut **tx)
        .await?;
        match survivor.map(|(s,)| s) {
            Some(oldest) => {
                let candidate = match max_deleted_by_column.get(column_id) {
                    Some(max_deleted) if max_deleted.as_str() > oldest.as_str() => {
                        max_deleted.clone()
                    }
                    _ => oldest,
                };
                sqlx::query(
                    "UPDATE column_source_boundary SET oldest_fetched_id = $2 WHERE column_id = $1 AND oldest_fetched_id < $2",
                )
                .bind(column_id)
                .bind(&candidate)
                .execute(&mut **tx)
                .await?;
            }
            None => {
                sqlx::query("DELETE FROM column_source_boundary WHERE column_id = $1")
                    .bind(column_id)
                    .execute(&mut **tx)
                    .await?;
            }
        }
    }
    Ok(deleted)
}

async fn prune_impl(
    pool: &sqlx::PgPool,
    keep: i32,
    max_age_days: i32,
    max_size_mb: i32,
) -> Result<usize> {
    let mut deleted: i64 = 0;
    let mut tx = pool.begin().await?;

    if max_age_days > 0 {
        let cutoff = crate::store::note_cache::now_epoch() - max_age_days as i64 * 86_400;
        let ids: Vec<(String,)> = sqlx::query_as("SELECT id FROM note WHERE created_at < $1")
            .bind(cutoff)
            .fetch_all(&mut *tx)
            .await?;
        let ids: Vec<String> = ids.into_iter().map(|(id,)| id).collect();
        deleted += delete_matching_ids(&mut tx, &ids).await?;
    }
    if keep > 0 {
        let (total,): (i64,) = sqlx::query_as("SELECT COUNT(*) FROM note")
            .fetch_one(&mut *tx)
            .await?;
        let overflow = total - keep as i64;
        if overflow > 0 {
            let ids: Vec<(String,)> =
                sqlx::query_as("SELECT id FROM note ORDER BY created_at ASC, id ASC LIMIT $1")
                    .bind(overflow)
                    .fetch_all(&mut *tx)
                    .await?;
            let ids: Vec<String> = ids.into_iter().map(|(id,)| id).collect();
            deleted += delete_matching_ids(&mut tx, &ids).await?;
        }
    }
    tx.commit().await?;

    if max_size_mb > 0 {
        log::warn!(
            "max_size_mb is configured but has no effect on the Postgres cache backend \
             (byte-budget pruning is not supported here); use keep/max_age_days instead"
        );
    }
    Ok(deleted as usize)
}

async fn search_cache_impl(
    pool: &sqlx::PgPool,
    where_sql: &crate::filter::sql::SqlWhere,
    until_id: Option<&str>,
    limit: u32,
) -> Result<Vec<Note>> {
    use crate::filter::sql::{Dialect, SqlParam};

    // `w`はTQLコンパイラ(`filter/sql.rs`)が生成した固定文字列(`$n`番号付き)で、値は
    // 一切埋め込まず`w.params`(下でbind)経由のみで渡す設計のため、
    // `sqlx::AssertSqlSafe`でのラップは安全(監査済み)。
    let w = where_sql.render(Dialect::Postgres);
    let mut sql = format!(
        "SELECT n.id, n.payload FROM note n JOIN \"user\" u ON u.id = n.user_id WHERE ({})",
        w.sql
    );
    let mut next_placeholder = w.params.len() + 1;
    if until_id.is_some() {
        sql.push_str(&format!(" AND n.id < ${next_placeholder}"));
        next_placeholder += 1;
    }
    sql.push_str(&format!(" ORDER BY n.id DESC LIMIT ${next_placeholder}"));

    let mut query = sqlx::query_as::<_, (String, String)>(sqlx::AssertSqlSafe(sql));
    for p in &w.params {
        query = match p {
            SqlParam::Text(s) => query.bind(s.clone()),
            SqlParam::Real(x) => query.bind(*x),
        };
    }
    if let Some(u) = until_id {
        query = query.bind(u.to_string());
    }
    query = query.bind(limit as i64);

    let rows = query.fetch_all(pool).await?;
    resolve_payload_rows(pool, rows).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use testcontainers_modules::{
        postgres::Postgres,
        testcontainers::{runners::AsyncRunner, ContainerAsync},
    };

    #[test]
    fn tls_mode_maps_to_the_matching_pg_ssl_mode() {
        use crate::domain::DbTlsMode;
        assert!(matches!(pg_ssl_mode(DbTlsMode::Prefer), PgSslMode::Prefer));
        assert!(matches!(
            pg_ssl_mode(DbTlsMode::Require),
            PgSslMode::Require
        ));
        assert!(matches!(
            pg_ssl_mode(DbTlsMode::VerifyCa),
            PgSslMode::VerifyCa
        ));
        assert!(matches!(
            pg_ssl_mode(DbTlsMode::VerifyFull),
            PgSslMode::VerifyFull
        ));
    }

    /// Docker上の使い捨てPostgresへ接続し、スキーマが2回適用してもエラーにならず
    /// (冪等)、テーブルが実際に作成されることを確認する。CI常時実行はしない方針
    /// (`#[ignore]`、既存の実Misskey接続テストと同様)。
    #[tokio::test]
    #[ignore]
    async fn ensure_schema_is_idempotent_and_creates_tables() {
        let container = Postgres::default().start().await.unwrap();
        let port = container.get_host_port_ipv4(5432).await.unwrap();
        let pool = sqlx::postgres::PgPoolOptions::new()
            .connect(&format!(
                "postgres://postgres:postgres@127.0.0.1:{port}/postgres"
            ))
            .await
            .unwrap();

        ensure_schema(&pool).await.unwrap();
        ensure_schema(&pool).await.unwrap(); // 2回目も成功する(冪等)

        let count: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM information_schema.tables WHERE table_name = 'note'",
        )
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(count, 1);
    }

    /// Issue #409: 旧スキーマ(`user.instance_*` あり)の既存インストールが、
    /// `ensure_schema` で `instance` テーブルへ移行され、旧列が消え、再実行しても値が戻らないこと。
    #[tokio::test]
    #[ignore]
    async fn ensure_schema_migrates_legacy_instance_columns() {
        let container = Postgres::default().start().await.unwrap();
        let port = container.get_host_port_ipv4(5432).await.unwrap();
        let pool = sqlx::postgres::PgPoolOptions::new()
            .connect(&format!(
                "postgres://postgres:postgres@127.0.0.1:{port}/postgres"
            ))
            .await
            .unwrap();

        // 旧スキーマの user テーブルを手で作る(instance_* あり、avatar_blurhash は ensure_schema が追加する)
        sqlx::query(
            "CREATE TABLE \"user\" (
                id TEXT PRIMARY KEY, username TEXT NOT NULL, host TEXT, name TEXT, avatar_url TEXT,
                is_bot SMALLINT NOT NULL DEFAULT 0, is_cat SMALLINT NOT NULL DEFAULT 0,
                followers_count BIGINT NOT NULL DEFAULT 0, following_count BIGINT NOT NULL DEFAULT 0,
                notes_count BIGINT NOT NULL DEFAULT 0, emojis TEXT NOT NULL DEFAULT '{}',
                bio TEXT, banner_url TEXT,
                instance_name TEXT, instance_icon_url TEXT, instance_theme_color TEXT
            )",
        )
        .execute(&pool)
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO \"user\" (id, username, host, instance_name, instance_icon_url, instance_theme_color) VALUES
              ('u1', 'a', 'remote.example', 'Remote', 'https://remote.example/favicon.ico', '#ff8800'),
              ('u2', 'b', 'remote.example', 'Remote', 'https://remote.example/favicon.ico', '#ff8800'),
              ('u3', 'c', 'conflict.example', 'Aaa', 'https://conflict.example/a.ico', NULL),
              ('u4', 'd', 'conflict.example', 'Zzz', NULL, '#123456'),
              ('u5', 'e', NULL, 'Local', NULL, NULL),
              ('u6', 'f', 'empty.example', NULL, NULL, NULL)",
        )
        .execute(&pool)
        .await
        .unwrap();

        ensure_schema(&pool).await.unwrap();

        let total: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM instance")
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(total, 2, "ローカル(host NULL)と全列NULLのホストは移さない");
        let (name, icon, theme): (Option<String>, Option<String>, Option<String>) = sqlx::query_as(
            "SELECT name, icon_url, theme_color FROM instance WHERE host = 'conflict.example'",
        )
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(
            name.as_deref(),
            Some("Zzz"),
            "食い違う旧行は列ごとのMAXで1行に集約"
        );
        assert_eq!(icon.as_deref(), Some("https://conflict.example/a.ico"));
        assert_eq!(theme.as_deref(), Some("#123456"));

        let old_cols: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM information_schema.columns
             WHERE table_name = 'user' AND column_name LIKE 'instance\\_%'",
        )
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(old_cols, 0, "旧 instance_* 列は DROP される");

        // 移行後に更新した値は、ensure_schema を再実行しても戻らない
        sqlx::query("UPDATE instance SET name = 'Renamed' WHERE host = 'remote.example'")
            .execute(&pool)
            .await
            .unwrap();
        ensure_schema(&pool).await.unwrap();
        let name: String =
            sqlx::query_scalar("SELECT name FROM instance WHERE host = 'remote.example'")
                .fetch_one(&pool)
                .await
                .unwrap();
        assert_eq!(name, "Renamed");
    }

    /// Postgres接続の組み立て(host/port/database/user/password)が実際に使えることの確認。
    #[tokio::test]
    #[ignore]
    async fn connect_succeeds_against_running_postgres() {
        let container = Postgres::default().start().await.unwrap();
        let port = container.get_host_port_ipv4(5432).await.unwrap();
        let params = PostgresConnectParams {
            host: "127.0.0.1".into(),
            port,
            database: "postgres".into(),
            user: "postgres".into(),
            password: "postgres".into(),
            tls: Default::default(),
        };
        let backend = PostgresBackend::connect(&params).await.unwrap();
        let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM note")
            .fetch_one(backend.pool())
            .await
            .unwrap();
        assert_eq!(count, 0);
    }

    fn note(id: &str, created_at: i64) -> Note {
        use crate::domain::{DriveFile, User, Visibility};
        Note {
            id: id.into(),
            created_at,
            text: Some("hello https://example.com #rust".into()),
            cw: None,
            visibility: Visibility::Home,
            local_only: false,
            user: User {
                id: "u1".into(),
                username: "alice".into(),
                host: None,
                name: Some("Alice".into()),
                avatar_url: None,
                is_bot: false,
                is_cat: false,
                followers_count: 5,
                following_count: 3,
                notes_count: 42,
                emojis: std::collections::HashMap::new(),
                bio: None,
                banner_url: None,
                avatar_blurhash: None,
                instance: None,
            },
            reply_id: None,
            reply_user_id: None,
            reply: None,
            renote_id: None,
            renote: None,
            files: vec![DriveFile {
                id: "f1".into(),
                mime_type: "image/png".into(),
                is_sensitive: false,
                url: "http://x/f1".into(),
                thumbnail_url: None,
                name: "f1.png".into(),
                size: None,
            }],
            poll: None,
            tags: vec!["rust".into()],
            mentions: vec![],
            emojis: std::collections::HashMap::new(),
            channel_id: None,
            via: None,
            lang: None,
            reactions: std::collections::HashMap::from([("👍".into(), 3u32)]),
            reaction_count: 3,
            renote_count: 1,
            reply_count: 0,
            my_reaction: Some("👍".into()),
            is_renoted_by_me: false,
            is_favorited_by_me: false,
            is_pinned: false,
        }
    }

    /// 実DBテスト用のバックエンド。コンテナを一緒に持ち、drop でコンテナと匿名ボリュームを消す。
    /// フィールドは宣言順に drop されるので、接続プールを閉じてからコンテナを消す。
    struct TestBackend {
        backend: PostgresBackend,
        _container: ContainerAsync<Postgres>,
    }

    impl std::ops::Deref for TestBackend {
        type Target = PostgresBackend;
        fn deref(&self) -> &PostgresBackend {
            &self.backend
        }
    }

    async fn backend() -> TestBackend {
        let container = Postgres::default().start().await.unwrap();
        let port = container.get_host_port_ipv4(5432).await.unwrap();
        let params = PostgresConnectParams {
            host: "127.0.0.1".into(),
            port,
            database: "postgres".into(),
            user: "postgres".into(),
            password: "postgres".into(),
            tls: Default::default(),
        };
        let backend = PostgresBackend::connect(&params).await.unwrap();
        TestBackend {
            backend,
            _container: container,
        }
    }

    fn b(idx: u32, id: &str) -> (u32, String) {
        (idx, id.to_string())
    }

    /// source_idx=0 だけの境界を置き換える(単一ソース時代のテストを新APIへ移すためのヘルパー)。
    async fn set0(s: &PostgresBackend, column_id: &str, id: &str) {
        s.replace_fetch_boundaries(column_id, &[b(0, id)])
            .await
            .unwrap();
    }

    async fn extend0(s: &PostgresBackend, column_id: &str, id: &str) {
        s.extend_fetch_boundaries(column_id, &[b(0, id)])
            .await
            .unwrap();
    }

    async fn b0(s: &PostgresBackend, column_id: &str) -> Option<String> {
        s.get_fetch_boundaries(column_id)
            .await
            .unwrap()
            .into_iter()
            .find(|(i, _)| *i == 0)
            .map(|(_, v)| v)
    }

    #[tokio::test]
    #[ignore]
    async fn cache_roundtrip_preserves_note_and_order() {
        let s = backend().await;
        s.cache_notes("col1", &[note("n1", 100), note("n2", 200), note("n3", 150)])
            .await
            .unwrap();
        let got = s.load_cached("col1", 10).await.unwrap();
        assert_eq!(
            got.iter().map(|n| n.id.as_str()).collect::<Vec<_>>(),
            ["n2", "n3", "n1"]
        );
        assert_eq!(got[0].reactions.get("👍"), Some(&3));
    }

    #[tokio::test]
    #[ignore]
    async fn cache_roundtrip_restores_reply_and_drops_it_when_author_missing() {
        let s = backend().await;
        let mut n = note("n_reply", 200);
        let mut target = note("n_target", 100);
        target.user.id = "u_bob".into();
        target.user.username = "bob".into();
        target.user.name = Some("Bob".into());
        n.reply_id = Some("n_target".into());
        n.reply = Some(Box::new(target));
        s.cache_note("col1", &n).await.unwrap();

        let got = s.load_cached("col1", 10).await.unwrap();
        assert_eq!(got.len(), 1);
        let reply = got[0].reply.as_ref().expect("reply should be restored");
        assert_eq!(reply.user.name.as_deref(), Some("Bob"));

        sqlx::query("DELETE FROM \"user\" WHERE id = 'u_bob'")
            .execute(s.pool())
            .await
            .unwrap();
        let got = s.load_cached("col1", 10).await.unwrap();
        assert_eq!(
            got.len(),
            1,
            "返信先ユーザーの欠落でノート行ごと捨ててはいけない"
        );
        assert!(got[0].reply.is_none());
    }

    #[tokio::test]
    #[ignore]
    async fn upsert_note_removes_stale_reaction_after_unreact() {
        let s = backend().await;
        let mut n = note("n1", 100);
        n.reactions = std::collections::HashMap::from([("👍".into(), 3u32)]);
        s.cache_note("col1", &n).await.unwrap();

        n.reactions = std::collections::HashMap::new();
        n.reaction_count = 0;
        n.my_reaction = None;
        s.update_note(&n).await.unwrap();

        let (rc,): (i64,) = sqlx::query_as("SELECT COUNT(*) FROM note_reaction WHERE note_id='n1'")
            .fetch_one(s.pool())
            .await
            .unwrap();
        assert_eq!(rc, 0);
    }

    #[tokio::test]
    #[ignore]
    async fn upsert_note_stores_reply_user_id_column() {
        let s = backend().await;
        let mut n = note("n1", 100);
        n.reply_id = Some("r1".into());
        n.reply_user_id = Some("bob-id".into());
        s.cache_note("col1", &n).await.unwrap();

        let (stored,): (Option<String>,) =
            sqlx::query_as("SELECT reply_user_id FROM note WHERE id = 'n1'")
                .fetch_one(s.pool())
                .await
                .unwrap();
        assert_eq!(stored.as_deref(), Some("bob-id"));
    }

    #[tokio::test]
    #[ignore]
    async fn prune_removes_oldest_beyond_keep_and_related_rows() {
        let s = backend().await;
        s.cache_notes("col1", &[note("n1", 100), note("n2", 200), note("n3", 300)])
            .await
            .unwrap();
        let deleted = s.prune(2, 0, 0).await.unwrap();
        assert_eq!(deleted, 1);
        assert_eq!(s.note_count().await.unwrap(), 2);
        let (rc,): (i64,) = sqlx::query_as("SELECT COUNT(*) FROM note_reaction WHERE note_id='n1'")
            .fetch_one(s.pool())
            .await
            .unwrap();
        assert_eq!(rc, 0);
    }

    /// Issue #289回帰テスト: あるカラムに属する全ノートが1回のprune/削除操作で
    /// 削除された場合(生存ノート0件)、`SELECT MIN(note_id) ...`がNULLを含む1行を
    /// 返し非`Option<String>`列へのデコードに失敗していた。修正後は行自体が
    /// 返らなくなり、`column_source_boundary`の該当行も削除されることを確認する。
    #[tokio::test]
    #[ignore]
    async fn prune_removes_boundary_row_when_column_fully_emptied() {
        let s = backend().await;
        s.cache_notes("col1", &[note("n1", 100), note("n2", 200)])
            .await
            .unwrap();
        set0(&s, "col1", "n1").await;

        let deleted = s.prune(0, 1, 0).await.unwrap();

        assert_eq!(deleted, 2);
        assert_eq!(s.note_count().await.unwrap(), 0);
        assert!(b0(&s, "col1").await.is_none());
    }

    #[tokio::test]
    #[ignore]
    async fn search_cache_applies_predicate_and_until_id_boundary() {
        use crate::filter::{parser, sql};
        let s = backend().await;
        s.cache_notes("col1", &[note("a1", 300), note("a2", 200), note("a3", 100)])
            .await
            .unwrap();
        let ctx = sql::SqlCtx {
            my_ids: vec![],
            following_ids: None,
        };
        let expr = parser::parse_predicate("has_files").unwrap();
        let w = sql::build_where(&expr, &ctx).unwrap();
        let got = s.search_cache(&w, Some("a3"), 10).await.unwrap();
        assert_eq!(
            got.iter().map(|n| n.id.as_str()).collect::<Vec<_>>(),
            ["a2", "a1"]
        );
    }

    #[tokio::test]
    #[ignore]
    async fn search_cache_translates_regexp_to_postgres_tilde_operator() {
        use crate::filter::{parser, sql};
        let s = backend().await;
        s.cache_notes("col1", &[note("n1", 100)]).await.unwrap();
        let ctx = sql::SqlCtx {
            my_ids: vec![],
            following_ids: None,
        };
        let expr = parser::parse_predicate("text match \"rust\"").unwrap();
        let w = sql::build_where(&expr, &ctx).unwrap();
        let got = s.search_cache(&w, None, 10).await.unwrap();
        assert_eq!(got.len(), 1);
    }

    /// 部分一致の契約(Issue #583)。SQLite と同じケースを通る(`search_contract.rs`)。
    #[tokio::test]
    #[ignore]
    async fn search_cache_text_match_contract() {
        let s = backend().await;
        crate::store::search_contract::text_match_contract(&*s).await;
    }

    /// 正規表現(`match`)の契約(Issue #598)。
    #[tokio::test]
    #[ignore]
    async fn search_cache_regex_contract() {
        let s = backend().await;
        crate::store::search_contract::regex_contract(&*s).await;
    }

    /// 空集合リテラル(Issue #608)の契約。
    #[tokio::test]
    #[ignore]
    async fn search_cache_empty_set_contract() {
        let s = backend().await;
        crate::store::search_contract::empty_set_contract(&*s).await;
    }

    /// 未取得の `following`(Issue #670)の契約。
    #[tokio::test]
    #[ignore]
    async fn search_cache_following_contract() {
        let s = backend().await;
        crate::store::search_contract::following_contract(&*s).await;
    }

    /// `user.acct`(Issue #599)の契約。
    #[tokio::test]
    #[ignore]
    async fn search_cache_acct_contract() {
        let s = backend().await;
        crate::store::search_contract::acct_contract(&*s).await;
    }

    /// 除算(Issue #604)の契約。
    #[tokio::test]
    #[ignore]
    async fn search_cache_division_contract() {
        let s = backend().await;
        crate::store::search_contract::division_contract(&*s).await;
    }

    #[tokio::test]
    #[ignore]
    async fn search_cache_paging_contract() {
        let s = backend().await;
        crate::store::search_contract::paging_contract(&*s).await;
    }

    /// MCPのスコープ条件(Issue #557)が、PostgreSQLでも型エラーなく、期待どおりに絞ること。
    /// `local_only` はBOOLEAN列なので `NOT n.local_only` が通ること、`?`の振り直しで末尾に足した
    /// アカウントIDが正しい位置に入ることを確かめる。
    #[tokio::test]
    #[ignore]
    async fn mcp_scope_query_returns_only_attributed_public_or_home_notes() {
        use crate::domain::Visibility;
        use crate::mcp::query::{build_get, build_search, SearchParams};
        let s = backend().await;

        let mut p = note("p", 500);
        p.visibility = Visibility::Public;
        let mut h = note("h", 400);
        h.visibility = Visibility::Home;
        let mut f = note("f", 300);
        f.visibility = Visibility::Followers;
        let mut l = note("l", 200);
        l.visibility = Visibility::Public;
        l.local_only = true;
        let o = note("o", 450); // 他アカウントに帰属
        let x = note("x", 420); // 帰属なし
        s.cache_notes("col1", &[p, h, f, l, o, x]).await.unwrap();
        let ids = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        s.record_note_accounts("a1", &ids(&["p", "h", "f", "l"]))
            .await
            .unwrap();
        s.record_note_accounts("a2", &ids(&["o"])).await.unwrap();

        let q = build_search("a1", "one.example", &SearchParams::default()).unwrap();
        let got: Vec<String> = s
            .search_cache(&q.where_sql, q.until_id.as_deref(), q.limit)
            .await
            .unwrap()
            .into_iter()
            .map(|n| n.id)
            .collect();
        assert_eq!(got, vec!["p", "h"]);

        // フィルタ付き(パラメータが複数)でも、アカウントIDの位置がずれない。
        let q = build_search(
            "a1",
            "one.example",
            &SearchParams {
                text: Some("hello".into()),
                limit: Some(1),
                ..Default::default()
            },
        )
        .unwrap();
        let got: Vec<String> = s
            .search_cache(&q.where_sql, q.until_id.as_deref(), q.limit)
            .await
            .unwrap()
            .into_iter()
            .map(|n| n.id)
            .collect();
        assert_eq!(got, vec!["p"]);

        for (id, expected) in [("p", 1), ("h", 1), ("f", 0), ("l", 0), ("o", 0), ("x", 0)] {
            let q = build_get("a1", id).unwrap();
            let n = s
                .search_cache(&q.where_sql, None, q.limit)
                .await
                .unwrap()
                .len();
            assert_eq!(n, expected, "note {id}");
        }
    }

    /// Fix 1 (最終レビュー対応): `has_poll`/`is_bot`のようなbool系TQL述語がPostgresでも
    /// エラーにならず正しくフィルタされることを確認する回帰テスト。改修前は`bool_field`が
    /// 発行する`n.has_poll = 1`/`u.is_bot = 1`がBOOLEAN列に対して
    /// `operator does not exist: boolean = integer`で失敗していた。
    #[tokio::test]
    #[ignore]
    async fn search_cache_applies_boolean_predicates_without_type_error() {
        use crate::domain::{Poll, PollChoice};
        use crate::filter::{parser, sql};
        let s = backend().await;

        let mut with_poll = note("p1", 300);
        with_poll.poll = Some(Poll {
            choices: vec![
                PollChoice {
                    text: "a".into(),
                    votes: 0,
                    is_voted: false,
                },
                PollChoice {
                    text: "b".into(),
                    votes: 0,
                    is_voted: false,
                },
            ],
            multiple: false,
            expires_at: None,
        });
        let mut without_poll = note("p2", 200);
        without_poll.poll = None;
        s.cache_notes("col1", &[with_poll, without_poll])
            .await
            .unwrap();

        let ctx = sql::SqlCtx {
            my_ids: vec![],
            following_ids: None,
        };

        // has_poll = 1 相当
        let expr = parser::parse_predicate("has_poll").unwrap();
        let w = sql::build_where(&expr, &ctx).unwrap();
        let got = s.search_cache(&w, None, 10).await.unwrap();
        assert_eq!(
            got.iter().map(|n| n.id.as_str()).collect::<Vec<_>>(),
            ["p1"]
        );

        // pinned = 1 相当
        let mut pinned = note("p3", 100);
        pinned.is_pinned = true;
        s.cache_note("col1", &pinned).await.unwrap();
        let expr = parser::parse_predicate("pinned").unwrap();
        let w = sql::build_where(&expr, &ctx).unwrap();
        let got = s.search_cache(&w, None, 10).await.unwrap();
        assert_eq!(
            got.iter().map(|n| n.id.as_str()).collect::<Vec<_>>(),
            ["p3"]
        );

        // bot = 1 相当(u.is_bot)。他のテストノートと同じuser id("u1")を使うと、
        // usersテーブルの同一行を共有しているため`is_bot`の上書きが全ノートに波及して
        // しまう(userはnote単位ではなくid単位でupsertされる)。別ユーザーIDを使う。
        let mut bot_note = note("p4", 50);
        bot_note.user.id = "u_bot".into();
        bot_note.user.is_bot = true;
        s.cache_note("col1", &bot_note).await.unwrap();
        let expr = parser::parse_predicate("bot").unwrap();
        let w = sql::build_where(&expr, &ctx).unwrap();
        let got = s.search_cache(&w, None, 10).await.unwrap();
        assert_eq!(
            got.iter().map(|n| n.id.as_str()).collect::<Vec<_>>(),
            ["p4"]
        );
    }

    #[tokio::test]
    #[ignore]
    async fn fetch_boundary_roundtrip_and_extend_only_moves_older() {
        let s = backend().await;
        assert!(b0(&s, "col1").await.is_none());
        set0(&s, "col1", "n500").await;
        assert_eq!(b0(&s, "col1").await.as_deref(), Some("n500"));
        extend0(&s, "col1", "n300").await;
        assert_eq!(b0(&s, "col1").await.as_deref(), Some("n300"));
        extend0(&s, "col1", "n800").await;
        assert_eq!(b0(&s, "col1").await.as_deref(), Some("n300"));
    }

    #[tokio::test]
    #[ignore]
    async fn fetch_boundaries_multi_source_roundtrip_extend_and_prune() {
        let s = backend().await;
        assert!(s.get_fetch_boundaries("col1").await.unwrap().is_empty());

        s.replace_fetch_boundaries("col1", &[b(1, "n2"), b(0, "n1"), b(2, "")])
            .await
            .unwrap();
        assert_eq!(
            s.get_fetch_boundaries("col1").await.unwrap(),
            vec![b(0, "n1"), b(1, "n2"), b(2, "")]
        );

        s.extend_fetch_boundaries("col1", &[b(0, "n0"), b(1, "n9"), b(3, "n5")])
            .await
            .unwrap();
        assert_eq!(
            s.get_fetch_boundaries("col1").await.unwrap(),
            vec![b(0, "n0"), b(1, "n2"), b(2, ""), b(3, "n5")]
        );

        // prune: 全ソース行が生存最古IDまで引き上がる
        s.replace_fetch_boundaries("col1", &[b(0, "n1"), b(1, "")])
            .await
            .unwrap();
        s.cache_notes("col1", &[note("n1", 100), note("n2", 200), note("n3", 300)])
            .await
            .unwrap();
        assert_eq!(s.prune(2, 0, 0).await.unwrap(), 1);
        assert_eq!(
            s.get_fetch_boundaries("col1").await.unwrap(),
            vec![b(0, "n2"), b(1, "n2")]
        );

        s.clear_column_notes("col1").await.unwrap();
        assert!(s.get_fetch_boundaries("col1").await.unwrap().is_empty());
    }

    #[tokio::test]
    #[ignore]
    async fn extend_fetch_boundaries_moves_to_empty_string_and_never_back() {
        let s = backend().await;
        s.replace_fetch_boundaries("col1", &[b(0, "n500"), b(1, "n300")])
            .await
            .unwrap();

        // 既存行を ""(枯渇済み)へ延長できる
        s.extend_fetch_boundaries("col1", &[b(0, "")])
            .await
            .unwrap();
        assert_eq!(
            s.get_fetch_boundaries("col1").await.unwrap(),
            vec![b(0, ""), b(1, "n300")]
        );

        // 枯渇済みは、後から通常のIDで延長しても戻らない
        s.extend_fetch_boundaries("col1", &[b(0, "n1")])
            .await
            .unwrap();
        assert_eq!(
            s.get_fetch_boundaries("col1").await.unwrap(),
            vec![b(0, ""), b(1, "n300")]
        );
    }

    #[tokio::test]
    #[ignore]
    async fn prune_removes_every_source_row_when_multi_source_column_fully_pruned() {
        let s = backend().await;
        s.cache_notes("col1", &[note("old", 100)]).await.unwrap();
        s.replace_fetch_boundaries("col1", &[b(0, "old"), b(1, ""), b(2, "old")])
            .await
            .unwrap();

        assert_eq!(s.prune(0, 1, 0).await.unwrap(), 1);

        assert!(s.get_fetch_boundaries("col1").await.unwrap().is_empty());
    }

    /// 重複した source_idx は主キー違反で失敗し、トランザクションごとロールバックされて既存行が残る。
    #[tokio::test]
    #[ignore]
    async fn replace_fetch_boundaries_rejects_duplicate_source_idx_and_rolls_back() {
        let s = backend().await;
        s.replace_fetch_boundaries("col1", &[b(0, "n1"), b(1, "n2")])
            .await
            .unwrap();

        let result = s
            .replace_fetch_boundaries("col1", &[b(0, "n5"), b(0, "n6")])
            .await;

        assert!(result.is_err());
        assert_eq!(
            s.get_fetch_boundaries("col1").await.unwrap(),
            vec![b(0, "n1"), b(1, "n2")]
        );
    }

    /// 旧 `column_fetch_boundary` を持つ既存インストールが `ensure_schema` で
    /// `column_source_boundary` (source_idx=0) へ移行され、旧テーブルが消え、再実行しても壊れないこと。
    #[tokio::test]
    #[ignore]
    async fn ensure_schema_migrates_legacy_fetch_boundary_table() {
        let container = Postgres::default().start().await.unwrap();
        let port = container.get_host_port_ipv4(5432).await.unwrap();
        let pool = sqlx::postgres::PgPoolOptions::new()
            .connect(&format!(
                "postgres://postgres:postgres@127.0.0.1:{port}/postgres"
            ))
            .await
            .unwrap();

        sqlx::query("CREATE TABLE column_fetch_boundary (column_id TEXT PRIMARY KEY, oldest_fetched_id TEXT NOT NULL)")
            .execute(&pool)
            .await
            .unwrap();
        sqlx::query("INSERT INTO column_fetch_boundary VALUES ('c1', 'n100'), ('c2', 'n200')")
            .execute(&pool)
            .await
            .unwrap();

        ensure_schema(&pool).await.unwrap();

        let rows: Vec<(String, i32, String)> = sqlx::query_as(
            "SELECT column_id, source_idx, oldest_fetched_id FROM column_source_boundary ORDER BY column_id",
        )
        .fetch_all(&pool)
        .await
        .unwrap();
        assert_eq!(
            rows,
            vec![
                ("c1".to_string(), 0, "n100".to_string()),
                ("c2".to_string(), 0, "n200".to_string())
            ]
        );
        let legacy: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM information_schema.tables WHERE table_name = 'column_fetch_boundary'",
        )
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(legacy, 0, "旧テーブルは DROP される");

        // 移行後に更新した値は ensure_schema を再実行しても戻らない
        sqlx::query(
            "UPDATE column_source_boundary SET oldest_fetched_id = 'n50' WHERE column_id = 'c1'",
        )
        .execute(&pool)
        .await
        .unwrap();
        ensure_schema(&pool).await.unwrap();
        let v: String = sqlx::query_scalar(
            "SELECT oldest_fetched_id FROM column_source_boundary WHERE column_id = 'c1'",
        )
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(v, "n50");
    }

    /// 境界の書きロックの中で `clear_all_fetch_boundaries` を実行しても、実DBで詰まらず、全カラムの境界が
    /// 空になり、古い世代の書き込みが境界を復活させない(Issue #456。#453 の最終レビュー指摘)。
    ///
    /// 順序は、時間ではなく、合図(`mpsc` と `Semaphore`)で決める。読みロックを持つ書き込みが
    /// DB に書く直前で止まっている間に、`invalidate_boundaries` が書きロックを要求し、待たされる。
    /// その後で書き込みを放すと、書き込みが先に完了し(`boundaries_ok` は真のまま)、`clear` はその後に走る。
    /// 書きロックが無ければ、`clear` が書き込みより先に走り、後から入る書き込みが境界を復活させる。
    #[tokio::test]
    #[ignore]
    async fn clear_all_fetch_boundaries_inside_the_boundary_write_lock_completes_and_blocks_stale_writes(
    ) {
        use crate::fence::ColumnFence;
        use std::sync::Arc;
        use std::time::Duration;
        use tokio::sync::{mpsc, Semaphore};

        let s = Arc::new(backend().await);
        let fence = Arc::new(ColumnFence::default());
        let columns = ["c1", "c2", "c3", "c4"];
        for c in columns {
            set0(&s, c, "n500").await;
        }
        let (ready_tx, mut ready_rx) = mpsc::unbounded_channel();
        let gate = Arc::new(Semaphore::new(0));
        // 読みロックを持ったまま、DB に書く直前で止まる、実行中の取得
        let mut writers = Vec::new();
        for c in columns {
            let epoch = fence.begin(c);
            let (s, fence, ready_tx, gate) = (
                Arc::clone(&s),
                Arc::clone(&fence),
                ready_tx.clone(),
                Arc::clone(&gate),
            );
            writers.push(tokio::spawn(async move {
                fence
                    .write_if_current(c, &epoch, |boundaries_ok| async move {
                        ready_tx.send(()).unwrap();
                        gate.acquire().await.unwrap().forget();
                        if boundaries_ok {
                            s.extend_fetch_boundaries(c, &[b(0, "n100")]).await.unwrap();
                        }
                        boundaries_ok
                    })
                    .await
            }));
        }
        for _ in columns {
            ready_rx.recv().await.unwrap(); // 全員が、読みロックを持った
        }
        let late_epoch = fence.begin("c1"); // invalidate_boundaries より前に控える

        let invalidate = {
            let (s, fence) = (Arc::clone(&s), Arc::clone(&fence));
            tokio::spawn(async move {
                fence
                    .invalidate_boundaries(|| async { s.clear_all_fetch_boundaries().await })
                    .await
            })
        };
        tokio::task::yield_now().await;
        tokio::task::yield_now().await; // invalidate_boundaries が、書きロックの待ちに入る
        tokio::time::sleep(Duration::from_millis(200)).await; // 書きロックが無い実装なら、この間に clear が終わる
        assert!(
            !invalidate.is_finished(),
            "書きロックは、読みロックを持つ実行中の書き込みの完了を待つ"
        );

        gate.add_permits(columns.len()); // 実行中の書き込みを放す
        let cleared = tokio::time::timeout(Duration::from_secs(30), invalidate).await; // デッドロック検出の上限
        assert!(cleared
            .expect("書きロックの中の clear_all_fetch_boundaries が詰まらない")
            .unwrap()
            .is_ok());
        for writer in writers {
            assert_eq!(
                writer.await.unwrap(),
                Some(true),
                "実行中の書き込みは、書きロックより先に完了する"
            );
        }
        for c in columns {
            assert!(
                s.get_fetch_boundaries(c).await.unwrap().is_empty(),
                "{c}: 書き込みの後で clear が走り、空になる"
            );
        }
        let late = fence
            .write_if_current(
                "c1",
                &late_epoch,
                |boundaries_ok| async move { boundaries_ok },
            )
            .await;
        assert_eq!(
            late,
            Some(false),
            "invalidate_boundaries より前に控えた世代の境界の書き込みは、古い扱い"
        );
    }

    #[tokio::test]
    #[ignore]
    async fn note_account_records_idempotently_and_ignores_unknown_notes() {
        let s = backend().await;
        s.cache_notes("col1", &[note("n1", 100)]).await.unwrap();

        s.record_note_accounts("acc1", &["n1".to_string(), "ghost".to_string()])
            .await
            .unwrap();
        s.record_note_accounts("acc1", &["n1".to_string()])
            .await
            .unwrap();

        assert!(s.account_has_note("acc1", "n1").await.unwrap());
        assert!(!s.account_has_note("acc1", "ghost").await.unwrap());
        assert!(!s.account_has_note("acc2", "n1").await.unwrap());
    }

    #[tokio::test]
    #[ignore]
    async fn note_account_is_removed_together_with_the_note_by_prune() {
        let s = backend().await;
        s.cache_notes("col1", &[note("n1", 100), note("n2", 200), note("n3", 300)])
            .await
            .unwrap();
        s.record_note_accounts("acc1", &["n1".to_string(), "n3".to_string()])
            .await
            .unwrap();

        s.prune(2, 0, 0).await.unwrap();

        assert!(!s.account_has_note("acc1", "n1").await.unwrap());
        assert!(s.account_has_note("acc1", "n3").await.unwrap());
    }

    #[tokio::test]
    #[ignore]
    async fn note_account_is_empty_reports_whether_any_attribution_exists() {
        let s = backend().await;
        s.cache_notes("col1", &[note("n1", 100)]).await.unwrap();
        assert!(s.note_account_is_empty().await.unwrap());

        s.record_note_accounts("acc1", &["n1".to_string()])
            .await
            .unwrap();

        assert!(!s.note_account_is_empty().await.unwrap());
    }

    /// `column_note` に実体のないノート ID が残っていても、孤児の `note_account` 行を作らない。
    #[tokio::test]
    #[ignore]
    async fn note_account_backfill_ignores_column_note_rows_without_a_note() {
        let s = backend().await;
        s.cache_notes("col1", &[note("n1", 100)]).await.unwrap();
        sqlx::query("INSERT INTO column_note (column_id, note_id, received_at, created_at) VALUES ('col1', 'ghost', 0, 0)")
            .execute(s.pool())
            .await
            .unwrap();

        s.backfill_note_accounts("acc1", "col1").await.unwrap();

        assert!(s.account_has_note("acc1", "n1").await.unwrap());
        assert!(!s.account_has_note("acc1", "ghost").await.unwrap());
    }

    #[tokio::test]
    #[ignore]
    async fn note_account_forget_and_backfill_and_clear_column() {
        let s = backend().await;
        s.cache_notes("col1", &[note("n1", 100), note("n2", 200)])
            .await
            .unwrap();
        s.cache_notes("col2", &[note("n3", 300)]).await.unwrap();

        s.backfill_note_accounts("acc1", "col1").await.unwrap();
        s.backfill_note_accounts("acc1", "col1").await.unwrap(); // 冪等
        s.backfill_note_accounts("acc2", "col1").await.unwrap();
        assert!(s.account_has_note("acc1", "n1").await.unwrap());
        assert!(!s.account_has_note("acc1", "n3").await.unwrap());

        s.clear_column_notes("col1").await.unwrap();
        assert!(s.account_has_note("acc1", "n2").await.unwrap()); // カラム消去では帰属は消えない

        s.forget_account_notes("acc1").await.unwrap();
        assert!(!s.account_has_note("acc1", "n2").await.unwrap());
        assert!(s.account_has_note("acc2", "n2").await.unwrap());
    }

    // ---- TLS(Issue #540) ----

    use crate::domain::{DbTls, DbTlsMode};
    use crate::tls_testutil::TestPki;
    use testcontainers_modules::testcontainers::{
        core::{IntoContainerPort, WaitFor},
        GenericImage, ImageExt,
    };

    /// 私的 CA が署名した証明書で TLS を有効にした Postgres。drop でコンテナと匿名ボリュームを消す。
    struct TlsServer {
        _container: ContainerAsync<GenericImage>,
        port: u16,
    }

    async fn tls_server(pki: &TestPki) -> TlsServer {
        // コピーしたファイルは root 所有。Postgres は鍵の所有者とパーミッションを検査するので、
        // 起動前に postgres の所有・0600 にしてから公式のエントリポイントを実行する。
        let script = "cp /certs/server.crt /certs/server.key /var/lib/postgresql/ \
            && chown postgres /var/lib/postgresql/server.crt /var/lib/postgresql/server.key \
            && chmod 600 /var/lib/postgresql/server.key \
            && exec docker-entrypoint.sh postgres -c ssl=on \
               -c ssl_cert_file=/var/lib/postgresql/server.crt \
               -c ssl_key_file=/var/lib/postgresql/server.key";
        let container = GenericImage::new("postgres", "11-alpine")
            .with_exposed_port(5432.tcp())
            // 初期化用の一時サーバーは TCP を待ち受けないので、本番のサーバーだけが出す行を待つ。
            .with_wait_for(WaitFor::message_on_stderr("listening on IPv4 address"))
            .with_entrypoint("sh")
            .with_env_var("POSTGRES_PASSWORD", "postgres")
            .with_copy_to(
                "/certs/server.crt",
                pki.server_cert_pem.clone().into_bytes(),
            )
            .with_copy_to("/certs/server.key", pki.server_key_pem.clone().into_bytes())
            .with_cmd(["-c", script])
            .start()
            .await
            .unwrap();
        let port = container.get_host_port_ipv4(5432).await.unwrap();
        TlsServer {
            _container: container,
            port,
        }
    }

    fn tls_params(port: u16, tls: DbTls) -> PostgresConnectParams {
        PostgresConnectParams {
            host: "127.0.0.1".into(),
            port,
            database: "postgres".into(),
            user: "postgres".into(),
            password: "postgres".into(),
            tls,
        }
    }

    fn tls(mode: DbTlsMode, ca_pem: Option<&str>) -> DbTls {
        DbTls {
            mode,
            ca_pem: ca_pem.map(str::to_string),
        }
    }

    /// 接続が実際に TLS で暗号化されていること。
    async fn assert_encrypted(b: &PostgresBackend) {
        let ssl: bool =
            sqlx::query_scalar("SELECT ssl FROM pg_stat_ssl WHERE pid = pg_backend_pid()")
                .fetch_one(b.pool())
                .await
                .unwrap();
        assert!(ssl, "the connection is not encrypted");
    }

    async fn assert_tls_error(params: PostgresConnectParams, what: &str) {
        match PostgresBackend::connect(&params).await {
            Ok(_) => panic!("{what}: connected, but it should have been rejected"),
            Err(e) => assert!(e.to_string().contains("TLS error:"), "{what}: {e}"),
        }
    }

    /// SAN に `127.0.0.1` を持つ証明書のサーバーに、各モードで繋ぐ。
    #[tokio::test]
    #[ignore]
    async fn tls_modes_against_a_private_ca_server() {
        let pki = TestPki::new(&["127.0.0.1"]);
        let server = tls_server(&pki).await;
        let port = server.port;

        // 検証しないモードは、私的 CA のサーバーにも繋がる。接続は暗号化される。
        for mode in [DbTlsMode::Prefer, DbTlsMode::Require] {
            let b = PostgresBackend::connect(&tls_params(port, tls(mode, None)))
                .await
                .unwrap();
            assert_encrypted(&b).await;
        }

        // 正しい CA(PEM)を渡せば、検証系のモードが通る。
        for mode in [DbTlsMode::VerifyCa, DbTlsMode::VerifyFull] {
            let b = PostgresBackend::connect(&tls_params(port, tls(mode, Some(&pki.ca_pem))))
                .await
                .unwrap();
            assert_encrypted(&b).await;
        }

        // CA を渡さない(OS のストアに無い)、または別の CA では、検証系のモードが拒否する。
        let other = TestPki::unrelated_ca_pem();
        for mode in [DbTlsMode::VerifyCa, DbTlsMode::VerifyFull] {
            assert_tls_error(
                tls_params(port, tls(mode, None)),
                &format!("{mode:?} without a CA"),
            )
            .await;
            assert_tls_error(
                tls_params(port, tls(mode, Some(&other))),
                &format!("{mode:?} with another CA"),
            )
            .await;
        }
    }

    /// ホスト名(接続先 `127.0.0.1`)が証明書の SAN に無いとき、`VerifyFull` だけが拒否する。
    #[tokio::test]
    #[ignore]
    async fn verify_full_rejects_a_hostname_mismatch_but_verify_ca_accepts() {
        let pki = TestPki::new(&["db.example.test"]);
        let server = tls_server(&pki).await;
        let port = server.port;

        let b = PostgresBackend::connect(&tls_params(
            port,
            tls(DbTlsMode::VerifyCa, Some(&pki.ca_pem)),
        ))
        .await
        .unwrap();
        assert_encrypted(&b).await;

        assert_tls_error(
            tls_params(port, tls(DbTlsMode::VerifyFull, Some(&pki.ca_pem))),
            "VerifyFull with a mismatched hostname",
        )
        .await;
    }

    /// TLS を有効にしていない Postgres に、`Require` / 検証系は繋がらず、`Prefer` は従来どおり繋がる。
    #[tokio::test]
    #[ignore]
    async fn require_and_verify_fail_on_a_server_without_tls_but_prefer_connects() {
        let container = Postgres::default().start().await.unwrap();
        let port = container.get_host_port_ipv4(5432).await.unwrap();

        PostgresBackend::connect(&tls_params(port, tls(DbTlsMode::Prefer, None)))
            .await
            .unwrap();
        for mode in [
            DbTlsMode::Require,
            DbTlsMode::VerifyCa,
            DbTlsMode::VerifyFull,
        ] {
            assert_tls_error(
                tls_params(port, tls(mode, None)),
                &format!("{mode:?} without server TLS"),
            )
            .await;
        }
    }

    /// OS のストアに入れた私的 CA で、PEM を渡さなくても `VerifyFull` が通る(sqlx が OS のストアを読む)。
    /// `SSL_CERT_FILE` の書き換えは並列のテストと競合するので、環境変数つきの子プロセスで確かめる。
    #[tokio::test]
    #[ignore]
    async fn verify_full_trusts_a_ca_from_the_os_store() {
        let pki = TestPki::new(&["127.0.0.1"]);
        let server = tls_server(&pki).await;
        // 一時ファイルは tmpfs(`/tmp`)ではなく、テストのバイナリと同じ `target` 配下に置く。
        let ca_file = std::env::current_exe()
            .unwrap()
            .with_file_name(format!("tsumugi-os-ca-{}.pem", uuid::Uuid::new_v4()));
        std::fs::write(&ca_file, &pki.ca_pem).unwrap();

        let status = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "--ignored",
                "--exact",
                "store::postgres_backend::tests::os_store_child",
                "--nocapture",
            ])
            .env("SSL_CERT_FILE", &ca_file)
            .env("TSUMUGI_TEST_PG_TLS_PORT", server.port.to_string())
            .status()
            .unwrap();
        std::fs::remove_file(&ca_file).ok();
        assert!(status.success(), "the child process failed: {status}");
    }

    /// `verify_full_trusts_a_ca_from_the_os_store` の子プロセス用。環境変数が無ければ何もしない。
    #[tokio::test]
    #[ignore]
    async fn os_store_child() {
        let Ok(port) = std::env::var("TSUMUGI_TEST_PG_TLS_PORT") else {
            return;
        };
        // PEM は渡さない。信頼の出所は `SSL_CERT_FILE` が指す OS のストアだけ。
        let b = PostgresBackend::connect(&tls_params(
            port.parse().unwrap(),
            tls(DbTlsMode::VerifyFull, None),
        ))
        .await
        .unwrap();
        assert_encrypted(&b).await;
    }
}
