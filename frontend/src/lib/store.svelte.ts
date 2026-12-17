// アプリの ViewModel（Svelte 5 runes）。視覚カラム(GroupView)=タブ(TabView)の集合を保持し、
// Rust からの columnNote / columnNotification / columnConnectionState を購読して更新する。
import { commands, events, playNotifySound, speakNote, unwrap, unwrapAcc, formatError, ForbiddenError, vibrate } from "./ipc";
import { refreshLocale } from "./refreshLocale";
import type { GrantedFile } from "./ipc";
import {
  DEFAULT_SPEECH_SETTINGS,
  withColumnSpeechDefaults,
  withSpeechSettingsDefaults,
  type ColumnSpeechValue,
  type SpeechSettingsValue,
} from "./speechDefaults";
import { speechTextForColumnNote } from "./speechText";
import { RecentIds } from "./recentIds";
import { PendingColumnEvents, mergeById, type GapMarker } from "./pendingColumnEvents";
import { invalidateReactionUsers } from "./reactionUsersCache";
import { openUrl } from "@tauri-apps/plugin-opener";
import { convertFileSrc } from "@tauri-apps/api/core";
import { loadAssetBlobUrl } from "./assetBlob";
import { prewarmSoundChoice } from "./soundChoice";
import {
  isPermissionGranted,
  requestPermission,
  sendNotification,
} from "@tauri-apps/plugin-notification";
import type {
  Account,
  Note,
  ConnectionState,
  ColumnConnectionState,
  EmojiDef,
  NoteDraft_Deserialize as NoteDraft,
  VisibilityInput,
  OpenedColumn,
  NoteUpdate,
  ColumnKind,
  FilterQuery,
  Notification,
  MuteConfig,
  NotifyConfig,
  UiPrefs,
  CustomSyntaxTheme,
  LatestRelease,
  Clip,
  PaneNode,
  Edge,
  TqlEditMode,
  TqlCompletionItem,
  ScheduleCapabilities,
  DraftInput,
  MutePeriod,
  UserListMembership,
  ColumnSpeech,
  SpeechSettings,
  SpeechStatus,
} from "../bindings/tauri.gen";
import type { UnlistenFn } from "@tauri-apps/api/event";
import { isPluginAction, parsePluginAction, type KeyAction, type PluginKeyAction } from "./keymap";
import { findPluginAction, notify, runPlugin } from "./plugins.svelte";
import { unicodeEmojiUrl, type EmojiStyle } from "./emoji";
import { BACKGROUND_FIT_MODE_CSS, BACKGROUND_FIT_MODE_OBJECT_FIT } from "./backgroundFitMode";
import { BACKGROUND_POSITION_CSS } from "./backgroundPosition";
import { applyUiScale, normalizeUiScale, UI_SCALE_DEFAULT } from "./uiScale";
import { DEFAULT_PINNED_EMOJIS } from "./unicodeEmojiList";
import { withRecentEmojiUsage } from "./recentEmojis";
import { applyThemeColors, applySyntaxColors, findPreset, parseThemeRef } from "./theme";
import { applyCustomCss } from "./customCss";
import { isMobilePlatform } from "./platform";
import { adjacentColumnId, canMoveAdjacentColumn, type AdjacentDirection } from "./swipeNav";
import { t } from "./i18n";
import { uiMessageText } from "./uiMessage";

/// `updateUiPrefs` の引数。オブジェクトは変更したいキーだけ。関数は、実行時点の最新の値を受け取って
/// 変更したいキーを返す(最新の値から派生する更新や、条件付きの更新に使う。空のオブジェクトを返すと何もしない)。
export type UiPrefsPatch = Partial<UiPrefs> | ((cur: UiPrefs) => Partial<UiPrefs>);

const MAX_NOTES = 300; // タブあたり DOM に保持する上限（仮想化-lite）
const GAP_CONTINUE_MAX_PAGES = 10; // 「省略された投稿を表示」1クリックあたりの取得ページ上限（Issue #148）
const UPDATE_CHECK_INTERVAL_MS = 4 * 60 * 60 * 1000; // 新バージョン確認の間隔（4時間）
const PRUNE_INTERVAL_MS = 6 * 60 * 60 * 1000; // ノートキャッシュ間引きの間隔（6時間）
const SERVER_MUTE_SYNC_INTERVAL_MS = 6 * 60 * 60 * 1000; // サーバー側ミュートの定期同期の間隔（6時間。Issue #456）
/// 時限ミュートの期限の後、再同期するまでの余裕(ms)。サーバーとの時計のずれで、期限の直前に同期して
/// まだ有効に見えるのを避ける(Rust 側は `expiresAt <= 現在時刻` を期限切れとして除外する)。
const MUTE_EXPIRY_SYNC_SLACK_MS = 1_000;
/// 再同期までの待ちの下限(ms)。期限が過去・直近のとき、同期の連打にならないようにする。
const MUTE_EXPIRY_SYNC_MIN_DELAY_MS = 5_000;
/// 期限後の再同期が失敗したときの再試行(Issue #545)。1分から倍々で、最大5回(約31分)。
/// スリープ復帰直後でネットワークが戻っていない、などの一時的な失敗で、期限切れの反映が
/// 次の定期同期(6時間)まで遅れないようにする。それでも駄目なら、定期同期に任せる。
const MUTE_EXPIRY_RETRY_BASE_MS = 60_000;
const MUTE_EXPIRY_RETRY_MAX = 5;

/// タブ = 1タイムライン。
export interface TabView {
  id: string;
  accountId: string;
  kind: ColumnKind;
  /// 種別＋アカウントから自動生成した名前
  title: string;
  /// ユーザが付けたカスタム名（無ければ自動生成名を使う）
  customTitle: string | null;
  /// 適用中フィルタ（編集モーダルのプレフィル用）
  filter: FilterQuery;
  /// タブ単位の通知フィルタ（設定→通知のグローバルスイッチと両方ONで発火）
  notifyDesktop: boolean;
  notifySound: boolean;
  /// このタブの通知音（プリセットID/data URL）。空文字なら設定→通知のグローバル選択を継承
  notifySoundChoice: string;
  /// このタブの読み上げ設定(Issue #625)。全体(`app.speech.enabled`)と両方オンのときだけ読み上げる。
  speech: ColumnSpeechValue;
  notes: Note[];
  notifications: Notification[];
  state: ConnectionState;
  loadingMore: boolean;
  /// 起動時ギャップ埋めが gap_fill_limit 等で打ち切られたまま残っている空白（Issue #148）。
  /// boundaryId のノート直後(より過去側)にタイムライン上で区切り線+ボタンを描画する。
  gapMarker: { boundaryId: string; targetId: string } | null;
  /// fillRemainingGap の多重実行防止フラグ。loadingMore とは独立して持つ
  /// (スクロールでの追加読み込みとギャップ埋め継続を同時に走らせても問題ないが、
  /// ボタンの二重クリックだけは防ぎたいため)。
  fillingGap: boolean;
  /// `updateColumn` がタブの内容(ソース/フィルタ)を差し替えるたびに増える世代カウンタ(Issue #446)。
  /// backfill 系の非同期処理は呼び出し前の値を控え、結果が返った時に変わっていたら捨てる。
  epoch: number;
  selectedNoteId: string | null;
  /// 矢印キー(note.next/note.prev)で選択を動かすたびに増える世代カウンタ。
  /// NoteCard はこれが変化した時だけ scrollIntoView する(タブの再マウントや
  /// モバイルのrole変化(prev/next→active)では変化しないため、意図しない
  /// 自動スクロールを防ぐ／Issue #363)。selectNote(クリック/タップ選択)では
  /// 増やさない。
  selectionMoveSeq: number;
}

/// タブに表示する名前（カスタム名優先）。
export function tabName(t: TabView): string {
  return t.customTitle || kindLabel(t.kind);
}

/// 視覚カラム = タブの集合。幅と並び順を持ち、アクティブタブを表示する。
export interface GroupView {
  id: string;
  width: number;
  /// true ならウィンドウ幅に応じて自動調整(flex)。false なら width(px) 固定
  auto: boolean;
  tabs: TabView[];
  activeTabId: string;
}

/// 投稿フォーム(返信/引用の文脈、または共有インテント由来の初期値つき)
export interface ComposeState {
  accountId: string;
  replyTo?: Note;
  quoteOf?: Note;
  /// 共有インテント等から受け取った初期本文(Issue #116)。既存の入力があれば上書きしない。
  text?: string;
  /// 共有インテントや貼り付けで受け取った添付ファイル(Issue #116)。パスではなく、Rust が持つ識別子と表示名(Issue #612)。
  files?: GrantedFile[];
}

export type LogLevel = "info" | "success" | "warn" | "error";

// リアクションピッカーの所有者トークン。同じノートが複数のNoteCard（Renote直後の
// オリジナル＋Renote版の並列表示や、複数カラムでの重複表示）に同時に描画されうるため、
// noteId一致だけでは開いた側とは別のインスタンスにもピッカーが出てしまう。
// マウス操作は各NoteCardインスタンス固有のオブジェクト参照で、キーボード操作は
// フォーカス中タブのtabIdで識別し、一致するインスタンスだけが表示するようにする。
// id/tabId は文字列で保持する。$state はオブジェクトを深くプロキシするため、
// オブジェクト参照(===)で持つと state 経由で読み出した側が別プロキシになり
// 常に不一致になる（一意な文字列なら値比較になるためこの問題を回避できる）。
export type ReactPickerToken =
  | { kind: "instance"; id: string }
  | { kind: "keyboard"; tabId: string };
/// Backstage（操作ログ/エラー）の1エントリ。
export interface LogEntry {
  id: number;
  at: number; // epoch ms
  level: LogLevel;
  text: string;
  reauthAccountId?: string; // 403由来のエラーなら、再認証を促すボタンをBackstageが描画する
}

class AppStore {
  accounts = $state<Account[]>([]);
  /// トークンを持たないアカウントのID(設定のインポート直後など。Issue #544/#553)。起動時に取得し、
  /// 再認証・削除で更新する。Set は $state の深い追跡の対象ではないため、更新は必ず新しい Set に差し替える。
  needsLogin = $state<Set<string>>(new Set());
  groups = $state<GroupView[]>([]);
  paneRoot = $state<PaneNode>({ type: "split", id: "boot", direction: "row", children: [] });
  booting = $state(true);
  /// クライアント側予約の変化(投稿・失敗・期限切れ)のたびに増える。予約一覧(ScheduledModal)が、
  /// 開いている間にローカル予約を読み直す合図に使う。
  scheduledPostTick = $state(0);
  errorModal = $state<string | null>(null);
  compose = $state<ComposeState | null>(null);
  // スマホでは投稿欄を常時表示せず、モーダルとして開く(Issue #34/#35)。
  // openCompose() から一元的に開閉するので、返信/引用/新規投稿のどの経路でも自動で開く。
  showComposeModal = $state(false);
  emojis = $state<Record<string, EmojiDef[]>>({});
  mute = $state<MuteConfig>({ ngWords: [], ngUsers: [], ngInstances: [] });
  notify = $state<NotifyConfig>({ desktop: false, sound: false, soundChoice: "" });
  /// 読み上げの全体設定(Issue #625)。起動時に `getSpeechSettings` で上書きする。
  speech = $state<SpeechSettingsValue>({ ...DEFAULT_SPEECH_SETTINGS });
  /// 読み上げの状態(エンジンに繋がらない等)。`SpeechStatusChanged` で更新する。
  speechStatus = $state<SpeechStatus>({ type: "unknown" });
  // TSUMUGI_SAFE_MODE で起動しているか。true の間はカスタムCSSを適用しない（Issue #93）。
  safeMode = $state(false);
  ui = $state<UiPrefs>({
    theme: "auto",
    defaultColumnWidth: 300,
    keymap: {},
    fontFamily: "",
    backgroundKind: null,
    backgroundPath: null,
    backgroundDim: 0,
    backgroundBlur: 0,
    columnOpacity: 100,
    backgroundFitMode: "cover",
    backgroundPosition: "center",
    pinnedEmojis: DEFAULT_PINNED_EMOJIS,
    recentEmojis: [],
    uiMode: "auto",
    composePosition: "top",
    tabBarPosition: "top",
    defaultAccountId: "",
    emojiStyle: "twemoji",
    gapFillLimit: 200,
    customThemes: [],
    mediaThumbnailHeight: 200,
    noteCacheLimit: 10000,
    noteCacheMaxAgeDays: 0,
    noteCacheMaxSizeMb: 0,
    avatarRadius: 20,
    uiScale: UI_SCALE_DEFAULT,
  });
  // キーボード操作: フォーカス中カラムと、開いているリアクションピッカー
  focusedGroupId = $state<string | null>(null);
  reactPicker = $state<{ noteId: string; token: ReactPickerToken } | null>(null);
  // Backstage: 操作ログ・エラー（新しいものが先頭）
  logs = $state<LogEntry[]>([]);
  #logSeq = 0;
  // Backstage右下のステータス表示用（Krile風: DB件数/流速/起動からの経過）
  bootedAt = $state(Date.now());
  noteCount = $state(0);
  noteRatePerMin = $state(0);
  // ノート/通知カードの相対時刻表示を定期的に再計算させるための共有時計（Issue #256）。
  // カードごとにsetIntervalを持たせず、アプリ全体で1本のタイマーを共有する。
  now = $state(Date.now());
  #clockTimer: ReturnType<typeof setInterval> | null = null;
  #statsTimer: ReturnType<typeof setInterval> | null = null;
  // 新バージョン通知（Issue #4）。起動時/「Tsumugiについて」表示時/数時間おきに確認する。
  updateAvailable = $state<LatestRelease | null>(null);
  #updateCheckTimer: ReturnType<typeof setInterval> | null = null;
  #loggedUpdateVersion: string | null = null;
  // ノートキャッシュの間引き（Issue #6）。起動時と数時間おきに実行する。
  #pruneTimer: ReturnType<typeof setInterval> | null = null;
  // サーバー側ミュート/ブロック・ワードミュートの定期同期（Issue #456）。Web側での変更を、次の起動や
  // 再認証を待たずに反映する。ミュートはめったに変えないので、間隔は数時間。
  #serverMuteSyncTimer: ReturnType<typeof setInterval> | null = null;
  /// アカウントごとの、時限ミュートの期限切れ再同期のタイマー(Issue #545)。
  #muteExpiryTimers = new Map<string, ReturnType<typeof setTimeout>>();
  /// アカウントごとの、ミュート集合の再取得を始めた順の番号と、結果を反映した最新の番号。結果が前後して
  /// 届いたとき、先に始めた古い結果で、後に始めた操作のタイマーを消さないために使う。
  #muteSyncSeq = new Map<string, { started: number; applied: number }>();
  // theme="auto"時、OSのprefers-color-scheme変化にライブ追従するためのmatchMediaリスナー解除関数。
  // #applyTheme が呼ばれるたびに前回分を解除してから張り直すことで、リスナーの多重登録を防ぐ。
  #themeMediaCleanup: (() => void) | null = null;
  // 背景が動画の間だけ生成し、document.body に固定配置する <video> 要素。
  // #applyBackground が呼ばれるたびに再利用し、種類が変わったら display を切り替える。
  #bgVideoEl: HTMLVideoElement | null = null;
  // #bgVideoEl.src に設定済みの背景動画の元パス(UiPrefs.backgroundPath)。フェッチ済みかどうかの
  // 判定に使う(WebKitGTKのvideo要素はasset://を直接読めないため、asset://ではなくblob: URLを
  // src に使う。#loadBackgroundVideoBlob 参照)。
  #bgVideoSourcePath: string | null = null;
  // #bgVideoSourcePath に対応する blob: URL。切り替え時に確実に revoke してメモリリークを防ぐ。
  #bgVideoBlobUrl: string | null = null;
  // 背景画像も同様に、asset:// を CSS の background-image から直接読めない環境があるため
  // blob: URL 経由で --bg-image に渡す(#loadBackgroundImageBlob 参照)。
  // #bgImageSourcePath は取得を開始した元パスで、重複取得の抑止と古いレスポンスの破棄に使う。
  #bgImageSourcePath: string | null = null;
  #bgImageBlobUrl: string | null = null;

  #unlisten: UnlistenFn[] = [];
  // columnId -> 直近の接続状態。resumeColumn/addColumn の await 解決前に届いた
  // ColumnConnectionState イベントを取りこぼさないための記録(タブがまだ groups に
  // 挿入されておらず #findTab が見つけられない一瞬の間に Connected が来て捨てられる、
  // という起動時レースが実際にあった)。#makeTab がタブ生成時にここから初期状態を拾う。
  #connState = new Map<string, ConnectionState>();
  // タブがまだ無いカラム宛てに届いたイベントの一時保管(Issue #648)。
  #pending = new PendingColumnEvents(MAX_NOTES);
  // 一覧を差し替えている最中のカラム。ギャップ埋めのイベントは保管して、差し替えの後に反映する。
  #holding = new Set<string>();
  // 直近に reconnecting を経由した columnId の集合。「再接続しました」ログを、
  // 起動時の connecting→connected ではなく実際の再接続時にだけ出すための判定に使う
  // (reconnecting→connecting→connected と必ず connecting を経由するため、
  // 直前状態が connecting かどうかでは区別できない)。
  #wasReconnecting = new Set<string>();
  // 認証失敗(接続の Error)のログを出したアカウント -> そのログの id。同じアカウントの複数カラムが
  // 同時に Error になるので、ログと「再認証」ボタンはアカウントごとに 1 回だけ出す(Issue #622)。
  // ログが残っている間だけ抑止する(上限で流れ落ちた・クリアされた後は、次の Error でもう一度出す)。
  // そのアカウントの再認証が成功したら外す(再認証したのにまた失敗したら、もう一度出す)。
  #authErrorLogId = new Map<string, number>();

  /// Tauri イベント購読をすべて解除する。dev の HMR で古いインスタンスの
  /// リスナーが残り通知が多重化するのを防ぐために使う（本番では未使用）。
  teardown() {
    for (const u of this.#unlisten) u();
    this.#unlisten = [];
    if (this.#clockTimer !== null) {
      clearInterval(this.#clockTimer);
      this.#clockTimer = null;
    }
    if (this.#statsTimer !== null) {
      clearInterval(this.#statsTimer);
      this.#statsTimer = null;
    }
    if (this.#pruneTimer !== null) {
      clearInterval(this.#pruneTimer);
      this.#pruneTimer = null;
    }
    if (this.#updateCheckTimer !== null) {
      clearInterval(this.#updateCheckTimer);
      this.#updateCheckTimer = null;
    }
    if (this.#serverMuteSyncTimer !== null) {
      clearInterval(this.#serverMuteSyncTimer);
      this.#serverMuteSyncTimer = null;
    }
    for (const timer of this.#muteExpiryTimers.values()) clearTimeout(timer);
    this.#muteExpiryTimers.clear();
    this.#muteSyncSeq.clear();
    // devのHMRで古いインスタンスが破棄される際、背景動画用のblob: URLを解放する
    // (#loadBackgroundVideoBlob参照)。放置するとリロードごとにメモリが積み上がる。
    if (this.#bgVideoBlobUrl) {
      URL.revokeObjectURL(this.#bgVideoBlobUrl);
      this.#bgVideoBlobUrl = null;
    }
    // #applyBackgroundがdocument.bodyにprependした<video>要素も併せて取り除く。
    // これを怠ると、次のインスタンス(HMR後の新しいAppStore)が新しい<video>を追加するたびに
    // 古い要素がDOMに孤立して残り、同じz-indexのpaint順で古い方が手前に残り続けてしまう
    // (前に設定していた背景動画が消えず表示され続ける不具合の原因になっていた)。
    if (this.#bgVideoEl) {
      this.#bgVideoEl.remove();
      this.#bgVideoEl = null;
    }
    this.#bgVideoSourcePath = null;
    this.#releaseBackgroundImage();
  }

  async boot() {
    this.booting = true;
    this.bootedAt = Date.now();
    try {
      this.accounts = await unwrap(commands.listAccounts());
      await this.#loadNeedsLogin();
      void this.#refreshInstanceMeta();
      this.mute = await unwrap(commands.getMute());
      const notify = await unwrap(commands.getNotify());
      this.notify = { ...notify, soundChoice: notify.soundChoice ?? "" };
      prewarmSoundChoice(this.notify.soundChoice ?? "");
      // IPC のモックが `data: null` を返すテストでも落ちないよう、null は無視する。
      const speech = await unwrap(commands.getSpeechSettings());
      if (speech) this.speech = withSpeechSettingsDefaults(speech);
      const speechStatus = await unwrap(commands.getSpeechStatus());
      if (speechStatus && typeof speechStatus.type === "string") this.speechStatus = speechStatus;
      const ui = await unwrap(commands.getUiPrefs());
      // セーフモードは復旧手段なので、取得に失敗したら fail-closed（CSSを適用しない側）に倒す。
      this.safeMode = await commands.isSafeMode().catch(() => true);
      this.ui = {
        ...ui,
        keymap: ui.keymap ?? {},
        fontFamily: ui.fontFamily ?? "",
        backgroundKind: ui.backgroundKind ?? null,
        backgroundPath: ui.backgroundPath ?? null,
        backgroundDim: ui.backgroundDim ?? 0,
        backgroundBlur: ui.backgroundBlur ?? 0,
        columnOpacity: ui.columnOpacity ?? 100,
        defaultAccountId: ui.defaultAccountId ?? "",
        emojiStyle: ui.emojiStyle ?? "twemoji",
        gapFillLimit: ui.gapFillLimit ?? 200,
        customThemes: ui.customThemes ?? [],
        codeHighlightTheme: ui.codeHighlightTheme ?? "auto",
        customSyntaxThemes: ui.customSyntaxThemes ?? [],
        mediaThumbnailHeight: ui.mediaThumbnailHeight ?? 200,
        noteCacheLimit: ui.noteCacheLimit ?? 10000,
        noteCacheMaxAgeDays: ui.noteCacheMaxAgeDays ?? 0,
        noteCacheMaxSizeMb: ui.noteCacheMaxSizeMb ?? 0,
        instanceTicker: ui.instanceTicker ?? "remote",
        catMode: ui.catMode ?? "respect",
        avatarRadius: ui.avatarRadius ?? 20,
        uiScale: normalizeUiScale(ui.uiScale),
        customCss: ui.customCss ?? "",
        uiLanguage: ui.uiLanguage ?? "auto",
      };
      this.#applyTheme(this.ui.theme);
      this.#applySyntaxTheme(this.ui.codeHighlightTheme ?? "auto", this.ui.customSyntaxThemes ?? []);
      this.#applyFont(this.ui.fontFamily ?? "");
      this.#applyBackground(this.ui);
      this.#applyAvatarRadius(this.ui.avatarRadius ?? 20);
      this.#applyUiScale(this.ui.uiScale);
      this.#applyMediaThumbnailHeight(this.ui.mediaThumbnailHeight ?? 200);
      this.#applyCustomCss();
      // サーバ側ミュート/ブロックを同期（カラム復元前に済ませ、初期取得へ反映）
      await Promise.all(this.#loggedInAccounts().map((a) => this.#syncServerMutes(a.id)));
      await this.#subscribe();
      const groupDefs = await unwrap(commands.listGroups());
      this.groups = groupDefs.map((g) => ({ id: g.id, width: g.width, auto: g.auto, tabs: [], activeTabId: "" }));
      this.paneRoot = await unwrap(commands.loadPaneLayout());
      const tabDefs = await unwrap(commands.listColumns());
      for (const tab of tabDefs) {
        // トークンなしのアカウントのカラムは開かない(再認証の完了後に #resumeAccountColumns が開く)。
        if (this.needsLogin.has(tab.accountId)) continue;
        try {
          const opened = await unwrap(commands.resumeColumn(tab.id));
          this.#insertTab(opened);
          this.#captureInitial(opened.column.id, opened.notes);
        } catch (e) {
          this.#pending.discard(tab.id);
          this.#logFailure(e);
        }
      }
      this.#log("success", t("log_boot_done"));
    } catch (e) {
      this.#logFailure(e);
    } finally {
      this.booting = false;
    }
    // スケジューラの最初の処理は webview ができる前に走り、そのときのイベントは受け取れない。
    // 閉じている間に期限切れ・失敗になったローカル予約は、ここで一度読んで知らせる。
    void this.#notifyUnfinishedLocalScheduled();
    await this.#pollStats();
    if (this.#statsTimer !== null) clearInterval(this.#statsTimer);
    this.#statsTimer = setInterval(() => void this.#pollStats(), 10_000);

    void this.checkForUpdate();
    if (this.#updateCheckTimer !== null) clearInterval(this.#updateCheckTimer);
    this.#updateCheckTimer = setInterval(() => void this.checkForUpdate(), UPDATE_CHECK_INTERVAL_MS);

    void this.#pruneNoteCache();
    if (this.#pruneTimer !== null) clearInterval(this.#pruneTimer);
    this.#pruneTimer = setInterval(() => void this.#pruneNoteCache(), PRUNE_INTERVAL_MS);

    if (this.#serverMuteSyncTimer !== null) clearInterval(this.#serverMuteSyncTimer);
    this.#serverMuteSyncTimer = setInterval(() => void this.#syncAllServerMutes(), SERVER_MUTE_SYNC_INTERVAL_MS);

    if (this.#clockTimer !== null) clearInterval(this.#clockTimer);
    this.#clockTimer = setInterval(() => (this.now = Date.now()), 5_000);
  }

  /// 起動時に、アカウントごとのローカル予約を一度読み、期限切れ・失敗のものがあれば全アカウント分を
  /// まとめて1回だけログ(Backstage)で知らせる(Issue #60 B)。ScheduledPostFailed イベントと同じ
  /// error レベル。アカウント単位の取得失敗は黙って飛ばす(予約一覧を開けば分かる)。
  async #notifyUnfinishedLocalScheduled() {
    const lists = await Promise.all(
      this.accounts.map((a) => unwrap(commands.listLocalScheduledNotes(a.id)).catch(() => [])),
    );
    const all = lists.flat();
    const expired = all.filter((n) => n.status === "expired").length;
    const failed = all.filter((n) => n.status === "failed").length;
    if (expired + failed === 0) return;
    const parts = [expired > 0 ? t("log_scheduled_expired", { count: expired, shown: expired }) : "", failed > 0 ? t("log_scheduled_failed", { count: failed, shown: failed }) : ""].filter(Boolean);
    this.#log("error", t("log_scheduled_left", { parts: parts.join(t("common_list_separator")) }));
  }

  /// 設定の上限に従ってノートキャッシュから古いノートを削除する（Issue #6）。失敗しても
  /// 致命的でないのでログのみ（削除件数が0件超の時だけBackstageに記録し、
  /// 通常運用では静かにしておく）。他の定期同期処理（#syncServerMutes）とログ文言を揃えている。
  async #pruneNoteCache() {
    try {
      const deleted = await unwrap(commands.pruneNoteCache());
      if (deleted > 0) this.#log("info", t("log_cache_pruned", { count: deleted, shown: deleted }));
    } catch (e) {
      this.#log("warn", t("log_cache_prune_failed", { error: String(e) }));
    }
  }

  /// GitHub Releases を確認し、新しいバージョンがあれば updateAvailable にセットして
  /// Backstage へ記録する（Issue #4）。起動時・「Tsumugiについて」表示時・数時間おきに呼ばれる。
  /// 同じバージョンを複数回ログに出さないよう、ログは初回検知時だけに絞る。
  async checkForUpdate() {
    try {
      const latest = await unwrap(commands.checkLatestRelease());
      this.updateAvailable = latest;
      if (latest && this.#loggedUpdateVersion !== latest.version) {
        this.#loggedUpdateVersion = latest.version;
        this.#log("info", t("log_update_available", { version: latest.version }));
      }
    } catch {
      // オフライン等での失敗は静かに無視する（バックグラウンドの補助チェックのため）
    }
  }

  /// DBキャッシュ済みノート総数と、直近1分に「投稿された」(created_at基準)ノート件数を取得する。
  /// DBへのINSERT時刻ではなく実際の投稿時刻で数えることで、起動時ギャップ埋めや上スクロールでの
  /// 過去取得時に古いノートをまとめてupsertしても流速が誤って跳ね上がらないようにしている。
  async #pollStats() {
    try {
      const nowSec = Math.floor(Date.now() / 1000);
      const [count, recent] = await Promise.all([
        unwrap(commands.noteCount()),
        unwrap(commands.notesSince(nowSec - 60)),
      ]);
      this.noteCount = count;
      this.noteRatePerMin = recent;
    } catch {
      // ステータス表示用の補助情報なので、失敗してもログには出さず静かに諦める
    }
  }

  #makeTab(opened: OpenedColumn): TabView {
    const acc = this.accounts.find((a) => a.id === opened.column.accountId);
    const src = kindLabel(opened.column.kind);
    return {
      id: opened.column.id,
      accountId: opened.column.accountId,
      kind: opened.column.kind,
      title: acc ? `${src} @${acc.username}` : src,
      customTitle: opened.column.title,
      filter: opened.column.filter,
      notifyDesktop: opened.column.notifyDesktop,
      notifySound: opened.column.notifySound,
      notifySoundChoice: opened.column.notifySoundChoice,
      speech: withColumnSpeechDefaults(opened.column.speech),
      notes: opened.notes,
      notifications: opened.notifications,
      state: this.#connState.get(opened.column.id) ?? "connecting",
      loadingMore: false,
      gapMarker: null,
      fillingGap: false,
      selectedNoteId: null,
      selectionMoveSeq: 0,
      epoch: 0,
    };
  }

  /// OpenedColumn を該当グループに差し込む（無ければグループを作る）。
  #insertTab(opened: OpenedColumn) {
    let g = this.groups.find((x) => x.id === opened.group.id);
    if (!g) {
      g = { id: opened.group.id, width: opened.group.width, auto: opened.group.auto, tabs: [], activeTabId: "" };
      this.groups = [...this.groups, g];
    }
    const tab = this.#makeTab(opened);
    // タブが挿入される前に Error が届いていた場合(#connState から拾った)は、ここで再認証の導線を出す。
    if (tab.state === "error") this.#logAuthError(tab.accountId);
    g.tabs = [...g.tabs, tab];
    if (!g.activeTabId) g.activeTabId = tab.id;
    if (!this.focusedGroupId) this.focusedGroupId = g.id;
    // タブが無い間に届いたイベントを反映する(Issue #648)。
    this.#flushPending(tab.id);
    return tab;
  }

  /// ギャップ埋めと一時保管の内容を、通知音・デスクトップ通知・読み上げなしで一覧へ入れる。
  #mergeSilently(tab: TabView, notes: Note[], notifications: Notification[], gapMarker: GapMarker | null) {
    if (notes.length > 0) {
      const known = new Set(tab.notes.map((n) => n.id));
      const fresh = notes.filter((n) => !known.has(n.id));
      tab.notes = mergeById(tab.notes, fresh).slice(0, MAX_NOTES);
      this.#captureInitial(tab.id, fresh);
    }
    if (notifications.length > 0) {
      tab.notifications = mergeById(tab.notifications, notifications).slice(0, MAX_NOTES);
    }
    if (gapMarker) tab.gapMarker = gapMarker;
  }

  #flushPending(columnId: string) {
    const tab = this.#findTab(columnId);
    if (!tab) return;
    const pending = this.#pending.take(columnId);
    if (pending) this.#mergeSilently(tab, pending.notes, pending.notifications, pending.gapMarker);
  }

  // ---- Backstage（操作ログ） ----

  static #LOG_CAP = 300;
  // Rust側の log::Level には無い "success" は info 相当として送る。
  static #RUST_LEVEL: Record<LogLevel, "error" | "warn" | "info"> = {
    error: "error",
    warn: "warn",
    info: "info",
    success: "info",
  };
  #log(level: LogLevel, text: string, reauthAccountId?: string) {
    this.logs = [
      { id: ++this.#logSeq, at: Date.now(), level, text, reauthAccountId },
      ...this.logs,
    ].slice(0, AppStore.#LOG_CAP);
    if (this.ui.enableFileLogging) void commands.logFrontendEvent(AppStore.#RUST_LEVEL[level], text);
  }
  /// Backstage(UI)には出さず、設定でONならRust側のファイルログにのみ書く
  /// (Issue #12調査用の詳細ログ。debugレベルなのでBackstageの通常ログよりファイル側でのみ見える)。
  #logDebug(text: string) {
    if (this.ui.enableFileLogging) void commands.logFrontendEvent("debug", text);
  }
  /// エラーをモーダル表示＋Backstage へ記録する共通処理。ユーザーの直接操作(Renote・
  /// リアクション・お気に入り・投票・クリップ追加・タブ名変更・カラム通知設定変更)の
  /// 失敗にのみ使う。それ以外は #logFailure を使う(Issue #183: 投稿欄下のグローバル
  /// バナーは廃止し、ユーザー注意が必要な場合のみモーダルで通知する)。
  /// ForbiddenError なら「再認証」アクションをログ行に付与する。
  #failModal(e: unknown) {
    const msg = String(e);
    this.errorModal = msg;
    this.#log("error", msg, e instanceof ForbiddenError ? e.accountId : undefined);
  }
  /// Backstage へは記録するが、バナー表示はしない。呼び出し元が自前のエラーUIを持つ場合に使う
  /// （#failをそのまま使うと、コンポーネント内表示と投稿欄下のバナーにエラーが二重に出てしまう）。
  #logFailure(e: unknown) {
    const msg = String(e);
    this.#log("error", msg, e instanceof ForbiddenError ? e.accountId : undefined);
  }

  /// paneRoot(ペイン分割ツリー)を読み書きするコマンド(splitPane/discardEmptyGroup/
  /// setPaneAuto/resizePane/movePane/moveTab/addColumn/closeColumn)はどれもRust側で
  /// 「木全体を読む→1ノード変更→木全体を保存」という同じ形をしており、2つが並行に
  /// 飛ぶと後発の保存が先発の変更を握り潰すレースになる(Issue #274/#276/#278)。
  /// splitPane/discardEmptyGroup/setPaneAuto/resizePane/endDragGroup/endDragTab/
  /// addColumn/closeTabの8つのメソッドは必ずこのキューを経由させることで、互いに対して
  /// 1本の直列実行チェーンにまとめている。
  #paneWriteQueue: Promise<unknown> = Promise.resolve();

  #queuePaneWrite<T>(fn: () => Promise<T>): Promise<T> {
    const result = this.#paneWriteQueue.then(fn, fn);
    this.#paneWriteQueue = result.catch(() => {});
    return result;
  }

  clearLogs() {
    this.logs = [];
  }
  /// store の非同期フロー外(単発の子コンポーネント操作等)から失敗を報告する共通口。
  /// 背景処理からの呼び出しのためモーダルは出さず、Backstageログにのみ記録する。
  reportError(e: unknown) {
    this.#logFailure(e);
  }

  #allTabs(): TabView[] {
    return this.groups.flatMap((g) => g.tabs);
  }
  #findTab(tabId: string): TabView | undefined {
    for (const g of this.groups) {
      const t = g.tabs.find((t) => t.id === tabId);
      if (t) return t;
    }
    return undefined;
  }

  setActiveTab(groupId: string, tabId: string) {
    const g = this.groups.find((x) => x.id === groupId);
    if (g) g.activeTabId = tabId;
    this.focusedGroupId = groupId;
  }

  /// モバイル版のカラム間Scroll Snap確定時に呼ぶ(Issue #296)。タブは変えず、
  /// フォーカスのみ対象カラムへ移す。存在しないgroupIdなら何もしない。
  focusColumn(groupId: string) {
    if (!this.groups.some((g) => g.id === groupId)) return;
    this.focusedGroupId = groupId;
  }

  /// タッチ長押しドラッグ確定時、および「…」メニューの「左/右に移動」から呼ぶ(Issue #354)。
  /// 対象はtopLevelLeafGroupIds上でgroupIdと隣接するtop-level leafカラムのみ(ネストした
  /// 分割配下のカラムは対象外)。移動できない場合(端、対象外のgroupId)は何もしない。
  canMoveColumnAdjacent(groupId: string, direction: AdjacentDirection): boolean {
    return canMoveAdjacentColumn(this.paneRoot, groupId, direction);
  }

  /// 実際に表示順を決めているのはthis.groups(フラット配列)ではなくpaneRoot(木)なので、
  /// デスクトップのドラッグ&ドロップ(endDragGroup)と同じくmovePaneで木を書き換え、
  /// loadPaneLayoutで木を取り直す。"prev"は隣のカラムの手前(Edge::Left)、"next"は
  /// 隣のカラムの直後(Edge::Right)へ差し込む＝隣と1つ入れ替わる。
  async moveColumnAdjacent(groupId: string, direction: AdjacentDirection) {
    const otherId = adjacentColumnId(this.paneRoot, groupId, direction);
    if (!otherId) return;
    const edge: Edge = direction === "prev" ? "left" : "right";
    await this.#queuePaneWrite(async () => {
      try {
        await unwrap(commands.movePane(groupId, otherId, edge));
        this.paneRoot = await unwrap(commands.loadPaneLayout());
      } catch (e) {
        this.#logFailure(e);
      }
    });
  }

  /// タブ名を変更（空なら自動生成名に戻す）。永続化して即反映。
  async renameTab(tabId: string, title: string) {
    const trimmed = title.trim();
    const value = trimmed.length > 0 ? trimmed : null;
    const tab = this.#findTab(tabId);
    if (tab) tab.customTitle = value;
    try {
      await unwrap(commands.renameColumn(tabId, value));
    } catch (e) {
      this.#failModal(e);
    }
  }

  /// タブ単位の通知設定（デスクトップ/音）を変更する。ストリームは張り直さない。
  async setColumnNotify(
    tabId: string,
    notifyDesktop: boolean,
    notifySound: boolean,
    notifySoundChoice: string,
  ) {
    const tab = this.#findTab(tabId);
    if (tab) {
      tab.notifyDesktop = notifyDesktop;
      tab.notifySound = notifySound;
      tab.notifySoundChoice = notifySoundChoice;
    }
    try {
      await unwrap(commands.setColumnNotify(tabId, notifyDesktop, notifySound, notifySoundChoice));
    } catch (e) {
      this.#failModal(e);
    }
  }

  /// タブ単位の読み上げ設定を変更する(Issue #625)。ストリームは張り直さない。
  /// 入力はすぐ表示に反映し(楽観的更新)、Rust が丸めて返した値で置き換える。失敗したら元の値に戻す。
  async setColumnSpeech(tabId: string, speech: ColumnSpeech) {
    const next = withColumnSpeechDefaults(speech);
    const tab = this.#findTab(tabId);
    const before = tab?.speech;
    if (tab) tab.speech = next;
    try {
      const saved = await unwrap(commands.setColumnSpeech(tabId, next));
      // IPC のモックが `null` を返すテストでも落ちないよう、返り値が無ければ入力のままにする。
      if (tab && saved) tab.speech = withColumnSpeechDefaults(saved);
    } catch (e) {
      if (tab && before) tab.speech = before;
      this.#failModal(e);
    }
  }

  /// 読み上げの全体設定を保存する。Rust が検証・整形した値を返すので、それを反映する。拒否されたら例外を投げる
  /// (設定画面が自分で理由を表示する)。
  async setSpeechSettings(settings: SpeechSettings) {
    this.speech = withSpeechSettingsDefaults(await unwrap(commands.setSpeechSettings(settings)));
  }

  /// 音声ファイルを選んで通知音として読み込む（data URL化のみ。保存は setColumnNotify/setNotify で）。
  /// ダイアログは Rust 側で開く(Issue #612)。キャンセルなら null。
  async pickNotifySoundFile(): Promise<string | null> {
    return unwrap(commands.pickNotifySound());
  }

  // ---- キーボード操作 ----

  #focusedGroup(): GroupView | undefined {
    return this.groups.find((g) => g.id === this.focusedGroupId) ?? this.groups[0];
  }
  #focusedTab(): TabView | undefined {
    const g = this.#focusedGroup();
    if (!g) return undefined;
    return g.tabs.find((t) => t.id === g.activeTabId) ?? g.tabs[0];
  }

  /// ノートをクリック等で選択（そのカラムにフォーカスも移す）。
  selectNote(tabId: string, noteId: string) {
    const t = this.#findTab(tabId);
    if (!t) return;
    t.selectedNoteId = noteId;
    for (const g of this.groups) {
      if (g.tabs.some((x) => x.id === tabId)) {
        this.focusedGroupId = g.id;
        break;
      }
    }
  }

  /// フォーカス中タブの選択を delta 分だけ動かす（ノートタブのみ）。
  #moveSelection(delta: number) {
    const t = this.#focusedTab();
    if (!t || t.kind.type === "notifications" || t.notes.length === 0) return;
    const cur = t.notes.findIndex((n) => n.id === t.selectedNoteId);
    let next = cur < 0 ? 0 : cur + delta;
    next = Math.max(0, Math.min(t.notes.length - 1, next));
    t.selectedNoteId = t.notes[next].id;
    t.selectionMoveSeq++;
  }

  /// フォーカスを隣のカラムへ。
  #moveFocusColumn(delta: number) {
    if (this.groups.length === 0) return;
    const idx = this.groups.findIndex((g) => g.id === this.focusedGroupId);
    const cur = idx < 0 ? 0 : idx;
    const next = Math.max(0, Math.min(this.groups.length - 1, cur + delta));
    this.focusedGroupId = this.groups[next].id;
  }

  #selectedNote(): { tab: TabView; note: Note } | null {
    const t = this.#focusedTab();
    if (!t || t.kind.type === "notifications") return null;
    let note = t.notes.find((n) => n.id === t.selectedNoteId);
    if (!note) {
      // 未選択なら先頭を選択して対象にする
      note = t.notes[0];
      if (!note) return null;
      t.selectedNoteId = note.id;
      t.selectionMoveSeq++;
    }
    return { tab: t, note };
  }

  /// プラグインの操作のキー(Issue #559)。ノートとユーザーは選択中のノートが対象。
  /// 投稿欄の操作は `ComposeBar` が受けるので、ここに届いたら投稿欄にフォーカスが無い。
  #runPluginKey(action: PluginKeyAction) {
    const p = parsePluginAction(action);
    const item = p && findPluginAction(p.pluginId, p.actionId);
    if (!item) return; // 無効・削除・問題ありは、何もしない
    if (item.on === "compose") {
      notify(t("plugin_key_no_compose"), true);
      return;
    }
    const sel = this.#selectedNote();
    if (!sel) {
      notify(t("plugin_key_no_note"), true);
      return;
    }
    const target = !sel.note.text && sel.note.renote ? sel.note.renote : sel.note; // 純粋Renoteは中身
    void runPlugin(
      sel.tab.accountId,
      item,
      item.on === "note" ? { type: "note", noteId: target.id } : { type: "user", userId: target.user.id },
    );
  }

  /// キーバインドから呼ばれるアクション実行。
  runKeyAction(action: KeyAction) {
    if (isPluginAction(action)) {
      this.#runPluginKey(action);
      return;
    }
    switch (action) {
      case "note.next":
        this.#moveSelection(1);
        return;
      case "note.prev":
        this.#moveSelection(-1);
        return;
      case "column.prev":
        this.#moveFocusColumn(-1);
        return;
      case "column.next":
        this.#moveFocusColumn(1);
        return;
      case "compose.new": {
        const t = this.#focusedTab();
        const accountId = t?.accountId ?? this.defaultAccountId();
        if (accountId) this.openCompose(accountId);
        return;
      }
    }
    // 以降は選択ノートが対象
    const sel = this.#selectedNote();
    if (!sel) return;
    const target = !sel.note.text && sel.note.renote ? sel.note.renote : sel.note; // 純粋Renoteは中身
    switch (action) {
      case "note.reply":
        this.openCompose(sel.tab.accountId, { replyTo: target });
        return;
      case "note.quote":
        this.openCompose(sel.tab.accountId, { quoteOf: target });
        return;
      case "note.renote":
        void this.renote(sel.tab.accountId, target.id);
        return;
      case "note.react": {
        const isOpen =
          this.reactPicker?.noteId === target.id &&
          this.reactPicker?.token.kind === "keyboard" &&
          this.reactPicker.token.tabId === sel.tab.id;
        this.reactPicker = isOpen
          ? null
          : { noteId: target.id, token: { kind: "keyboard", tabId: sel.tab.id } };
        return;
      }
      case "note.open": {
        const acc = this.accounts.find((a) => a.id === sel.tab.accountId);
        if (acc) void openUrl(`https://${acc.host}/notes/${target.id}`);
        return;
      }
    }
  }

  // ---- タブの D&D（グループ内並べ替え / グループ間移動） ----

  draggingTabId = $state<string | null>(null);

  #findTabLoc(tabId: string): { group: GroupView; index: number } | null {
    for (const g of this.groups) {
      const index = g.tabs.findIndex((t) => t.id === tabId);
      if (index >= 0) return { group: g, index };
    }
    return null;
  }

  startDragTab(tabId: string) {
    this.draggingTabId = tabId;
  }

  /// ドラッグ中タブを overTab の位置へ（別グループなら移動）。ライブ反映。
  dragOverTab(overGroupId: string, overTabId: string) {
    const dragId = this.draggingTabId;
    if (!dragId || dragId === overTabId) return;
    const src = this.#findTabLoc(dragId);
    const dst = this.groups.find((g) => g.id === overGroupId);
    if (!src || !dst) return;
    const tab = src.group.tabs[src.index];
    src.group.tabs = src.group.tabs.filter((t) => t.id !== dragId);
    const overIdx = dst.tabs.findIndex((t) => t.id === overTabId);
    const at = overIdx < 0 ? dst.tabs.length : overIdx;
    dst.tabs = [...dst.tabs.slice(0, at), tab, ...dst.tabs.slice(at)];
    dst.activeTabId = dragId;
    this.groups = this.groups.filter((g) => g.tabs.length > 0);
  }

  /// タブバーの空き部分に落とした = そのグループの末尾へ。
  dragOverTabBarEnd(groupId: string) {
    const dragId = this.draggingTabId;
    if (!dragId) return;
    const src = this.#findTabLoc(dragId);
    const dst = this.groups.find((g) => g.id === groupId);
    if (!src || !dst) return;
    if (src.group.id === groupId && src.index === src.group.tabs.length - 1) return;
    const tab = src.group.tabs[src.index];
    src.group.tabs = src.group.tabs.filter((t) => t.id !== dragId);
    dst.tabs = [...dst.tabs, tab];
    dst.activeTabId = dragId;
    this.groups = this.groups.filter((g) => g.tabs.length > 0);
  }

  async endDragTab() {
    const dragId = this.draggingTabId;
    this.draggingTabId = null;
    if (!dragId) return;
    const loc = this.#findTabLoc(dragId);
    if (!loc) return;
    await this.#queuePaneWrite(async () => {
      try {
        await unwrap(commands.moveTab(dragId, loc.group.id, loc.group.tabs.map((t) => t.id)));
        await unwrap(commands.reorderGroups(this.groups.map((g) => g.id)));
        // 移動元グループが空になっていればペイン分割ツリーも畳まれているため取り直す(Issue #31)。
        this.paneRoot = await unwrap(commands.loadPaneLayout());
      } catch (e) {
        this.#logFailure(e);
      }
    });
  }

  // ---- グループの並べ替え / 幅 ----

  draggingGroupId = $state<string | null>(null);
  dragOverEdgeTarget = $state<{ groupId: string; edge: Edge } | null>(null);

  startDragGroup(id: string) {
    this.draggingGroupId = id;
    this.dragOverEdgeTarget = null;
  }
  /// groupId(ドロップ先候補)上でのエッジ判定結果をハイライト用に保持するだけ。
  /// 木構造はここでは変更しない(実際の移動はendDragGroupでmovePaneを1回呼ぶ)。
  /// 自分自身へのドロップ(groupId === draggingGroupId)は常に対象外。
  dragOverPaneEdge(groupId: string, edge: Edge | null) {
    if (!edge || groupId === this.draggingGroupId) {
      this.dragOverEdgeTarget = null;
      return;
    }
    this.dragOverEdgeTarget = { groupId, edge };
  }
  async endDragGroup() {
    const draggedId = this.draggingGroupId;
    const target = this.dragOverEdgeTarget;
    this.draggingGroupId = null;
    this.dragOverEdgeTarget = null;
    if (!draggedId || !target) return;
    await this.#queuePaneWrite(async () => {
      try {
        await unwrap(commands.movePane(draggedId, target.groupId, target.edge));
        this.paneRoot = await unwrap(commands.loadPaneLayout());
      } catch (e) {
        this.#logFailure(e);
      }
    });
  }

  setGroupWidthLocal(groupId: string, width: number) {
    const g = this.groups.find((c) => c.id === groupId);
    if (g) g.width = width;
  }
  async persistGroupWidth(groupId: string, width: number) {
    try {
      await unwrap(commands.setGroupWidth(groupId, width));
    } catch (e) {
      this.#logFailure(e);
    }
  }

  async setGroupAuto(groupId: string, auto: boolean) {
    const g = this.groups.find((c) => c.id === groupId);
    if (g) g.auto = auto;
    try {
      await unwrap(commands.setGroupAuto(groupId, auto));
    } catch (e) {
      this.#logFailure(e);
    }
  }

  // ---- ペイン分割(Issue #31 Slice 1: 下方向のみ) ----

  async splitPane(groupId: string, direction: "row" | "column"): Promise<string | null> {
    return this.#queuePaneWrite(async () => {
      try {
        const newGroup = await unwrap(commands.splitPane(groupId, direction));
        const paneRoot = await unwrap(commands.loadPaneLayout());
        this.groups = [...this.groups, { id: newGroup.id, width: newGroup.width, auto: newGroup.auto, tabs: [], activeTabId: "" }];
        this.paneRoot = paneRoot;
        return newGroup.id;
      } catch (e) {
        this.#logFailure(e);
        return null;
      }
    });
  }

  /// splitPaneで作ったがタブ追加をキャンセルされた空グループを後始末する
  /// (discardEmptyGroupコマンドはタブが残っている場合は何もしないので、
  /// 成功時にも安全に呼べる)。
  async discardEmptyGroup(groupId: string) {
    const g = this.groups.find((x) => x.id === groupId);
    if (!g || g.tabs.length > 0) return; // 既にタブが追加済みなら何もしない
    await this.#queuePaneWrite(async () => {
      try {
        await unwrap(commands.discardEmptyGroup(groupId));
        const paneRoot = await unwrap(commands.loadPaneLayout());
        this.groups = this.groups.filter((x) => x.id !== groupId);
        this.paneRoot = paneRoot;
      } catch (e) {
        this.#logFailure(e);
      }
    });
  }

  /// groupIdのLeafがColumn分割の直下に居れば、そのノードid・現在のsize(固定時は
  /// 分割ブロックに対する絶対%)・autoを返す。Row分割の直下(または見つからない)ならnull。
  paneColumnContext(groupId: string): { nodeId: string; size: number; auto: boolean } | null {
    const search = (node: PaneNode): { nodeId: string; size: number; auto: boolean } | null => {
      if (node.type !== "split") return null;
      if (node.direction === "column") {
        const idx = node.children.findIndex(
          (c) => c.node.type === "leaf" && c.node.groupId === groupId,
        );
        if (idx >= 0) {
          const c = node.children[idx];
          return { nodeId: c.node.id, size: c.size ?? 50, auto: c.auto };
        }
      }
      for (const c of node.children) {
        const found = search(c.node);
        if (found) return found;
      }
      return null;
    };
    return search(this.paneRoot);
  }

  /// groupIdのLeafの「行スロット祖先」を返す: そのLeafがRow分割の直下ならLeaf自身
  /// (isLeaf=true、幅は今まで通りColumnGroup.width/autoで管理)、Column分割にネスト
  /// されているならその分割ブロック全体を表すSplitノード(isLeaf=false、幅は
  /// resizePane経由でこのnodeIdを指定して調整する)を返す。木全体が裸のLeaf1つ
  /// だけ(まだ一度も分割していない唯一のグループ)の場合もisLeaf=trueとして扱う。
  paneRowSlotContext(groupId: string): { nodeId: string; size: number; auto: boolean; isLeaf: boolean } {
    if (this.paneRoot.type === "leaf") {
      return { nodeId: this.paneRoot.id, size: 300, auto: false, isLeaf: true };
    }
    const containsGroup = (node: PaneNode): boolean =>
      node.type === "leaf" ? node.groupId === groupId : node.children.some((c) => containsGroup(c.node));
    const search = (
      node: PaneNode,
    ): { nodeId: string; size: number; auto: boolean; isLeaf: boolean } | null => {
      if (node.type !== "split") return null;
      if (node.direction === "row") {
        for (const c of node.children) {
          if (containsGroup(c.node)) {
            return { nodeId: c.node.id, size: c.size ?? 300, auto: c.auto, isLeaf: c.node.type === "leaf" };
          }
        }
        return null;
      }
      for (const c of node.children) {
        const found = search(c.node);
        if (found) return found;
      }
      return null;
    };
    return search(this.paneRoot) ?? { nodeId: "", size: 300, auto: false, isLeaf: true };
  }

  async setPaneAuto(nodeId: string, auto: boolean) {
    await this.#queuePaneWrite(async () => {
      try {
        await unwrap(commands.setPaneAuto(nodeId, auto));
        this.paneRoot = await unwrap(commands.loadPaneLayout());
      } catch (e) {
        this.#logFailure(e);
      }
    });
  }

  async resizePane(nodeId: string, size: number) {
    await this.#queuePaneWrite(async () => {
      try {
        await unwrap(commands.resizePane(nodeId, size));
        this.paneRoot = await unwrap(commands.loadPaneLayout());
      } catch (e) {
        this.#logFailure(e);
      }
    });
  }

  /// 認証失敗のログ(「再認証」ボタン付き)を、アカウントごとに、ログが残っている間は 1 回だけ出す。
  #logAuthError(accountId: string) {
    const prev = this.#authErrorLogId.get(accountId);
    if (prev !== undefined && this.logs.some((l) => l.id === prev)) return;
    const acc = this.accounts.find((a) => a.id === accountId);
    const who = acc ? `@${acc.username}@${acc.host}` : accountId;
    this.#log("error", t("log_auth_failed", { account: who }), accountId);
    this.#authErrorLogId.set(accountId, this.#logSeq);
  }

  /// ColumnConnectionState イベントの本体。`Error` は、ストリームのハンドシェイクが認証失敗(401)で
  /// 拒否されて Rust 側が再接続を止めたことを表す(他に Error になる経路は無い。Issue #622)。
  applyConnectionState(p: ColumnConnectionState) {
    // タブがまだ #insertTab 前でも(resumeColumn/addColumn の await 解決前に
    // Connected が届くことがある)状態を取りこぼさないよう、まず記録する。
    this.#connState.set(p.columnId, p.state);
    const tab = this.#findTab(p.columnId);
    if (!tab) return;
    tab.state = p.state;
    // 状態遷移を Backstage に記録（起動時の connecting→connected は除外）
    const name = tab.title;
    if (p.state === "error") {
      this.#logAuthError(tab.accountId);
    } else if (p.state === "reconnecting") {
      this.#wasReconnecting.add(p.columnId);
      this.#log("warn", t("log_reconnecting", { name }));
    } else if (p.state === "connected" && this.#wasReconnecting.delete(p.columnId)) {
      this.#log("success", t("log_reconnected", { name }));
    }
  }

  async #subscribe() {
    for (const u of this.#unlisten) u();
    this.#unlisten = [];

    this.#unlisten.push(
      await events.columnNote.listen((e) => {
        const tab = this.#findTab(e.payload.columnId);
        if (!tab) {
          this.#pending.addNotes(e.payload.columnId, [e.payload.note]);
          return;
        }
        // ライブでノートを受信できている = 接続は生きている証拠。ConnectionState イベントの
        // 取りこぼし(順序/タイミングの問題等)があっても、ここで自己修復する。
        if (tab.state !== "connected") tab.state = "connected";
        if (tab.notes.some((n) => n.id === e.payload.note.id)) return;
        tab.notes = [e.payload.note, ...tab.notes].slice(0, MAX_NOTES);
        // 通知カラム以外でも「このタブに新着ノートが届いたら」通知できる（タブごとの設定次第）。
        // 通知種別(main チャンネル)はサーバ側で自分の操作を除外するが、Home/Local 等の
        // ストリームは自分の投稿もそのまま流れてくるため、自分のノートは通知しない。
        const acc = this.accounts.find((a) => a.id === tab.accountId);
        const isOwn = acc && e.payload.note.user.id === acc.userId;
        const wantsDesktop = !isOwn && this.notify.desktop && tab.notifyDesktop;
        const wantsSound = !isOwn && this.notify.sound && tab.notifySound;
        if ((wantsDesktop || wantsSound) && this.#markNotified(`note:${e.payload.note.id}`)) {
          this.#logDebug(t("log_notify_note", { desktop: String(wantsDesktop), sound: String(wantsSound), tab: tabName(tab) }));
          if (wantsDesktop) void this.#osNotifyNote(tab, e.payload.note);
          if (wantsSound) this.#playTabSound(tab);
        }
        // 読み上げ(Issue #625)。通知音とは別の重複排除の枠(`#spoken`)を使う: 通知音が枠を消費しても読み上げは落とさない。
        const speechText = speechTextForColumnNote(e.payload.note, {
          isOwn: !!isOwn,
          globalEnabled: this.speech.enabled,
          column: tab.speech,
        });
        if (speechText && this.#markSpoken(e.payload.note.id)) {
          speakNote(tab.id, e.payload.note.id, speechText, (err) => this.#logDebug(t("log_speak_failed", { error: String(err) })));
        }
      }),
    );
    this.#unlisten.push(
      await events.columnGapFill.listen((e) => {
        const { columnId, notes, truncated, boundaryId, targetId } = e.payload;
        // 打ち切られた(=起点に追いつけなかった)場合のみマーカーをセットする。
        // truncated=false のイベントで既存マーカーを消すことはしない(Issue #148)。
        const marker = truncated && boundaryId && targetId ? { boundaryId, targetId } : null;
        const tab = this.#findTab(columnId);
        if (!tab || this.#holding.has(columnId)) {
          this.#pending.addNotes(columnId, notes, marker);
          return;
        }
        // 1件ずつの新着とは違い、新着通知/通知音は鳴らさない(不在中に溜まったノートで誤爆しないため)。
        this.#mergeSilently(tab, notes, [], marker);
      }),
    );
    this.#unlisten.push(
      await events.speechStatusChanged.listen((e) => {
        this.speechStatus = e.payload.status;
        if (e.payload.status.type === "error") {
          this.#log("warn", t("log_speech_unreachable", { message: uiMessageText(e.payload.status.message) }));
        }
      }),
    );
    this.#unlisten.push(
      await events.columnNotificationGapFill.listen((e) => {
        const { columnId, notifications } = e.payload;
        const tab = this.#findTab(columnId);
        if (!tab || this.#holding.has(columnId)) {
          this.#pending.addNotifications(columnId, notifications);
          return;
        }
        // ノートのギャップ埋めと同じ理由で、通知音/デスクトップ通知は鳴らさない(Issue #147)。
        this.#mergeSilently(tab, [], notifications, null);
      }),
    );
    this.#unlisten.push(
      await events.columnConnectionState.listen((e) => this.applyConnectionState(e.payload)),
    );
    this.#unlisten.push(
      await events.columnNoteUpdated.listen((e) => this.#applyNoteUpdate(e.payload)),
    );
    this.#unlisten.push(
      await events.columnNotification.listen((e) => {
        const tab = this.#findTab(e.payload.columnId);
        if (!tab) {
          this.#pending.addNotifications(e.payload.columnId, [e.payload.notification]);
          return;
        }
        const n = e.payload.notification;
        // 再接続ギャップ埋め(columnNotificationGapFill)は tab.notifications に無音で
        // 先に挿入することがある(Issue #147)。そのため「tab.notifications に既に
        // 存在するか」を先に見て早期returnすると、ギャップ埋めとレースした本物の
        // 新着通知(ライブ配信)まで無音/無ログで握り潰されてしまう。
        // 音/デスクトップ通知/ログは、このタブへのリスト反映の前に判定する。
        // 通知の到着タイミングを Backstage に残す。接続断→再接続のログと突き合わせれば
        // 「通知が謎のタイミングで届く」系の問題を後から追いやすくなる。
        const who = n.user ? `@${n.user.username}` : "";
        this.#log("info", t("log_notification_received", { subject: who ? `${n.type} ${who}` : n.type, tab: tabName(tab) }));
        // 発火条件は「設定→通知のグローバルスイッチ」と「このタブの通知設定」の両方がON。
        // デスクトップ通知 / 音は「通知IDでグローバルに1回だけ」。通知カラムが複数あると
        // 同じ通知が各カラムに届くため、ここで重複を弾く（このタブが望まない場合は
        // dedup 枠を消費しない＝別タブに同じ通知が来たときそちらで発火できるようにする）。
        // #markNotified は通知IDでグローバルに1回だけ消費するため、同一通知の重複配信
        // (ライブ二重配信やギャップ埋めとのレース)でも二重発火はしない。
        const wantsDesktop = this.notify.desktop && tab.notifyDesktop;
        const wantsSound = this.notify.sound && tab.notifySound;
        if ((wantsDesktop || wantsSound) && this.#markNotified(n.id)) {
          this.#logDebug(t("log_notify_fired", { desktop: String(wantsDesktop), sound: String(wantsSound), tab: tabName(tab) }));
          if (wantsDesktop) void this.#osNotify(n);
          if (wantsSound) this.#playTabSound(tab);
        }
        if (tab.notifications.some((x) => x.id === n.id)) return;
        tab.notifications = [n, ...tab.notifications].slice(0, MAX_NOTES);
      }),
    );
    this.#unlisten.push(
      await events.scheduledPostPosted.listen(() => {
        this.#log("success", t("log_scheduled_posted"));
        this.scheduledPostTick++;
      }),
    );
    this.#unlisten.push(
      await events.scheduledPostFailed.listen((e) => {
        this.#log("error", t("log_scheduled_post_failed", { message: uiMessageText(e.payload.message) }));
        this.scheduledPostTick++;
      }),
    );
  }

  #applyNoteUpdate(p: {
    columnId: string;
    noteId: string;
    update: NoteUpdate;
    actorId: string | null;
  }) {
    const tab = this.#findTab(p.columnId);
    if (!tab) return;

    if (p.update.type === "deleted") {
      tab.notes = tab.notes.filter((n) => n.id !== p.noteId);
      return;
    }
    const targets: Note[] = [];
    for (const n of tab.notes) {
      if (n.id === p.noteId) targets.push(n);
      if (n.renote && n.renote.id === p.noteId) targets.push(n.renote);
    }
    for (const notif of tab.notifications) {
      const n = notif.note;
      if (!n) continue;
      if (n.id === p.noteId) targets.push(n);
      if (n.renote && n.renote.id === p.noteId) targets.push(n.renote);
    }
    if (targets.length === 0) return;

    const isMine = p.actorId != null && this.#myUserIds().has(p.actorId);
    // このカラムのアカウント自身の操作か。myReaction はカラムのアカウント視点の値なので、
    // 他の自分のアカウント(isMine だが isOwn でない)の操作では触れない。
    const tabUserId = this.accounts.find((a) => a.id === tab.accountId)?.userId;
    const isOwn = p.actorId != null && p.actorId === tabUserId;
    for (const n of targets) {
      switch (p.update.type) {
        case "reacted":
          if (isOwn) {
            applyOwnReactionEvent(n, p.update);
            break;
          }
          if (isMine) break;
          n.reactions[p.update.reaction] = (n.reactions[p.update.reaction] ?? 0) + 1;
          n.reactionCount += 1;
          break;
        case "unreacted": {
          if (isOwn) {
            applyOwnReactionEvent(n, p.update);
            break;
          }
          if (isMine) break;
          const key = p.update.reaction;
          const next = (n.reactions[key] ?? 1) - 1;
          if (next <= 0) delete n.reactions[key];
          else n.reactions[key] = next;
          n.reactionCount = Math.max(0, n.reactionCount - 1);
          break;
        }
        case "pollVoted":
          if (isMine) break;
          if (n.poll && n.poll.choices[p.update.choice]) n.poll.choices[p.update.choice].votes += 1;
          break;
      }
    }
  }

  /// トークンを持たないアカウントのIDを取り直す。取れなければ空にする(従来どおり全アカウントを対象にする)。
  /// 失敗してもログは出さない(AccountsSection の「要ログイン」バッジと同じ扱いで、補助情報のため)。
  async #loadNeedsLogin() {
    try {
      this.needsLogin = new Set(await unwrap(commands.accountsWithoutToken()));
    } catch {
      this.needsLogin = new Set();
    }
  }

  #clearNeedsLogin(accountId: string) {
    if (!this.needsLogin.has(accountId)) return;
    this.needsLogin = new Set([...this.needsLogin].filter((id) => id !== accountId));
  }

  /// 通信してよいアカウント(トークンを持つもの)。
  #loggedInAccounts(): Account[] {
    return this.accounts.filter((a) => !this.needsLogin.has(a.id));
  }

  #myUserIds(): Set<string> {
    return new Set(this.accounts.map((a) => a.userId));
  }

  #captureInitial(tabId: string, notes: Note[]) {
    const ids = notes.map((n) => n.id);
    if (ids.length > 0) void commands.captureNotes(tabId, ids);
  }

  async addAccount(host: string): Promise<string> {
    const session = await unwrap(commands.startMiauth(host));
    await openUrl(session.url);
    return session.sessionId;
  }

  /// 再認証・追加の直後に、そのアカウントのカラムのうち画面に出ていないものを開き直す。
  /// 設定のインポート(Issue #544)でトークンなしのまま取り込んだアカウントのカラムは、
  /// 起動時の resumeColumn が認証エラーで失敗してタブが挿入されない。認証が通った時点で、
  /// 再起動なしに表示する。失敗はログのみ(再認証自体の成否には影響させない)。
  async #resumeAccountColumns(accountId: string) {
    try {
      const shown = new Set(this.groups.flatMap((g) => g.tabs.map((t) => t.id)));
      const defs = await unwrap(commands.listColumns());
      for (const def of defs) {
        if (def.accountId !== accountId || shown.has(def.id)) continue;
        try {
          const opened = await unwrap(commands.resumeColumn(def.id));
          this.#insertTab(opened);
          this.#captureInitial(opened.column.id, opened.notes);
        } catch (e) {
          this.#pending.discard(def.id);
          this.#logFailure(e);
        }
      }
    } catch (e) {
      this.#logFailure(e);
    }
  }

  /// 再認証の直後に、そのアカウントの接続が Error で止まっているカラムのストリームを張り直す
  /// (Issue #622)。Rust 側は認証失敗でタスクごと止めているので、新しいトークンで作り直させる。
  /// 失敗はログのみ(再認証自体の成否には影響させない)。
  async #reconnectErrorColumns(accountId: string) {
    const targets = this.groups
      .flatMap((g) => g.tabs)
      .filter((t) => t.accountId === accountId && t.state === "error");
    for (const t of targets) {
      try {
        await unwrap(commands.reconnectColumn(t.id));
        // 止まったタスクの購読(キャプチャ)は一緒に消えている。表示中のノートを張り直さないと、
        // そのリアクション・投票・削除が、アプリを再起動するまで反映されない。
        this.#captureInitial(t.id, t.notes);
      } catch (e) {
        this.#logFailure(e);
      }
    }
  }

  async completeAccount(sessionId: string) {
    const account = await unwrap(commands.completeMiauth(sessionId));
    const existingIdx = this.accounts.findIndex((a) => a.id === account.id);
    if (existingIdx === -1) {
      this.accounts = [...this.accounts, account];
      this.#log("success", t("log_account_added", { username: account.username, host: account.host }));
    } else {
      this.accounts = this.accounts.map((a, i) => (i === existingIdx ? account : a));
      this.#log("success", t("log_account_reauthed", { username: account.username, host: account.host }));
    }
    this.#clearNeedsLogin(account.id); // 認証が通ったので、通信の対象に戻す
    this.#authErrorLogId.delete(account.id); // 再認証したのにまた失敗したら、ログをもう一度出す
    // 起動時に取らなかった(トークンなしだった)インスタンス情報を取る。再認証自体は待たせない。
    void this.#refreshInstanceMeta([account]);
    await this.#syncServerMutes(account.id);
    await this.#resumeAccountColumns(account.id);
    await this.#reconnectErrorColumns(account.id);
  }

  /// 定期同期の1回分。発火時点の全アカウントを同期する(アカウントの追加・削除に追従する)。
  /// 成功のログは出さない(quiet)。失敗の警告は、`#syncServerMutes` が出す。
  async #syncAllServerMutes() {
    await Promise.all(this.#loggedInAccounts().map((a) => this.#syncServerMutes(a.id, { quiet: true })));
  }

  /// サーバ側ミュート/ブロック・ワードミュート(mutedWords)を同期（失敗しても致命的でないのでログのみ）。
  /// `quiet` のときは、成功時のログを出さない(定期実行で、Backstage のログが埋まるのを避ける)。
  /// 戻り値は、同期の結果(期限切れの再同期タイマーが、再試行するかどうかを決めるのに使う)。
  /// "forbidden" は再認証が要るので、再試行しても無駄。
  async #syncServerMutes(accountId: string, options: { quiet?: boolean } = {}): Promise<"ok" | "forbidden" | "failed"> {
    const seq = this.#beginMuteSync(accountId);
    try {
      const result = await unwrapAcc(accountId, commands.syncServerMutes(accountId));
      if (!options.quiet && (result.blockedUsers > 0 || result.wordRules > 0)) {
        this.#log(
          "info",
          t("log_server_mutes_synced", { users: result.blockedUsers, words: result.wordRules }),
        );
      }
      this.#applyMuteSync(accountId, seq, result.nextExpiryAt);
      return "ok";
    } catch (e) {
      if (e instanceof ForbiddenError) {
        this.#log("warn", t("log_server_mutes_forbidden"), e.accountId);
        return "forbidden";
      }
      this.#log("warn", t("log_server_mutes_failed", { error: String(e) }));
      return "failed";
    }
  }

  /// ミュート集合の再取得を始めるときに呼び、始めた順の番号を返す。
  #beginMuteSync(accountId: string): number {
    const state = this.#muteSyncSeq.get(accountId) ?? { started: 0, applied: 0 };
    state.started += 1;
    this.#muteSyncSeq.set(accountId, state);
    return state.started;
  }

  /// 再取得の結果で、期限切れのタイマーを張り直す。これより後に始めた再取得の結果が、すでに
  /// 反映済みなら、この結果は古いので何もしない。
  #applyMuteSync(accountId: string, seq: number, nextExpiryAt: number | null) {
    const state = this.#muteSyncSeq.get(accountId);
    if (state) {
      if (seq < state.applied) return;
      state.applied = seq;
    }
    this.#scheduleMuteExpirySync(accountId, nextExpiryAt);
  }

  /// 時限ミュートの最短の期限の後に、そのアカウントを1回だけ再同期するタイマーを張り直す(Issue #545)。
  /// 6時間以内に切れるものだけ張る(それより先は定期同期に任せる。長い setTimeout の上限も避けられる)。
  /// 発火時にそのアカウントが居なければ(削除された)、何もしない。
  #scheduleMuteExpirySync(accountId: string, nextExpiryAt: number | null) {
    const previous = this.#muteExpiryTimers.get(accountId);
    if (previous !== undefined) {
      clearTimeout(previous);
      this.#muteExpiryTimers.delete(accountId);
    }
    // 型は number | null だが、フィールドが欠けた結果(undefined)や NaN では、遅延が NaN になって
    // タイマーが即時に連打されるので、期限なしとして扱う。
    if (nextExpiryAt == null || !Number.isFinite(nextExpiryAt)) return;
    const delay = nextExpiryAt - Date.now() + MUTE_EXPIRY_SYNC_SLACK_MS;
    if (delay >= SERVER_MUTE_SYNC_INTERVAL_MS) return;
    this.#armMuteExpiryTimer(accountId, Math.max(delay, MUTE_EXPIRY_SYNC_MIN_DELAY_MS), 0);
  }

  /// `delayMs` 後に、そのアカウントを再同期するタイマーを1本張る。失敗(権限不足以外)したら、
  /// `attempt` を増やして倍々の間隔で再試行する(上限 `MUTE_EXPIRY_RETRY_MAX` 回)。成功すれば、
  /// 結果の次の期限で `#scheduleMuteExpirySync` が張り直す。
  #armMuteExpiryTimer(accountId: string, delayMs: number, attempt: number) {
    const timer = setTimeout(async () => {
      this.#muteExpiryTimers.delete(accountId);
      if (!this.#loggedInAccounts().some((a) => a.id === accountId)) return;
      const outcome = await this.#syncServerMutes(accountId, { quiet: true });
      // 同期の間に別のタイマーが張られていたら(ミュートの追加など)、そちらに任せる
      if (outcome !== "failed" || attempt >= MUTE_EXPIRY_RETRY_MAX || this.#muteExpiryTimers.has(accountId)) return;
      this.#armMuteExpiryTimer(accountId, MUTE_EXPIRY_RETRY_BASE_MS * 2 ** attempt, attempt + 1);
    }, delayMs);
    this.#muteExpiryTimers.set(accountId, timer);
  }

  /// 全アカウント分の接続先インスタンス情報（アイコン・名前・テーマカラー）を
  /// バックグラウンドで取得し、全アカウント分の取得がすべて完了してから、成功した
  /// ものだけまとめて app.accounts へ反映する（Instance Ticker「常に表示」モード用、
  /// Issue #103）。起動をブロックしないよう boot() からは await せずに呼ぶ。
  /// 個別の失敗はログのみ（次回起動で再試行される）。
  /// `targets` を渡すと、そのアカウントだけ取り直す(再認証の完了後に、そのアカウントだけ取る)。
  /// 省略時は、トークンを持つ全アカウント。
  async #refreshInstanceMeta(targets: Account[] = this.#loggedInAccounts()) {
    const results = await Promise.allSettled(
      targets.map((a) => unwrapAcc(a.id, commands.refreshInstanceMeta(a.id))),
    );
    for (const r of results) {
      if (r.status === "fulfilled") {
        const updated = r.value;
        this.accounts = this.accounts.map((a) => (a.id === updated.id ? updated : a));
      } else {
        this.#log("warn", t("log_instance_info_failed", { error: String(r.reason) }));
      }
    }
  }

  async removeAccount(accountId: string) {
    const acc = this.accounts.find((a) => a.id === accountId);
    await unwrap(commands.removeAccount(accountId));
    this.accounts = this.accounts.filter((a) => a.id !== accountId);
    this.#clearNeedsLogin(accountId);
    for (const t of this.#allTabs().filter((t) => t.accountId === accountId)) {
      await this.closeTab(t.id);
    }
    this.#log("info", t("log_account_removed", { account: acc ? `@${acc.username}@${acc.host}` : accountId }));
  }

  /// タブを追加する。`groupId` を指定するとそのカラムに、None なら新しいカラムを作る。
  async addColumn(
    accountId: string,
    kind: ColumnKind,
    filter: FilterQuery,
    groupId?: string,
    title?: string,
  ) {
    try {
      const { opened, paneRoot } = await this.#queuePaneWrite(async () => {
        const opened = await unwrapAcc(
          accountId,
          commands.addColumn(accountId, kind, filter, groupId ?? null),
        );
        // groupId未指定(新規グループ作成)の場合、バックエンドはpane_layoutにも
        // 追加している(Issue #31)ので、こちらも取り直しておく。
        // ここまでで追加は確定している。取り直しに失敗しても例外にはしない(呼び出し側の
        // モーダルが開いたままになり、再試行で同じカラムが重複する。Issue #615)。
        let paneRoot: PaneNode | null = null;
        try {
          paneRoot = await unwrap(commands.loadPaneLayout());
        } catch (e) {
          this.#failModal(e);
        }
        return { opened, paneRoot };
      });
      const tab = this.#insertTab(opened);
      if (paneRoot) this.paneRoot = paneRoot;
      const g = this.groups.find((x) => x.id === opened.group.id);
      if (g) g.activeTabId = tab.id;
      this.#captureInitial(opened.column.id, opened.notes);
      const name = title?.trim();
      if (name) await this.renameTab(tab.id, name);
      this.#log("success", t("log_column_added", { name: name || kindLabel(kind) }));
      return tab;
    } catch (e) {
      this.#logFailure(e);
      throw e;
    }
  }

  /// 既存タブのソース/フィルタ/名前を変更し、ストリームを張り直して内容を差し替える。
  async updateColumn(tabId: string, kind: ColumnKind, filter: FilterQuery, title?: string) {
    const name = title?.trim() || null;
    // ソース/フィルタが同一なら名前だけの変更。ストリーム再接続とキャッシュ破棄は不要(Issue #59)。
    const current = this.#findTab(tabId);
    if (current && sameJson(current.kind, kind) && sameJson(current.filter, filter)) {
      await this.renameTab(tabId, name ?? "");
      return;
    }
    // 差し替えの最中に届くギャップ埋めは、保管して、差し替えの後に反映する(Issue #648)。
    this.#pending.discard(tabId);
    this.#holding.add(tabId);
    try {
      const opened = await unwrap(commands.updateColumn(tabId, kind, filter, name));
      const tab = this.#findTab(tabId);
      if (tab) {
        tab.epoch += 1;
        const acc = this.accounts.find((a) => a.id === opened.column.accountId);
        const src = kindLabel(opened.column.kind);
        tab.kind = opened.column.kind;
        tab.filter = opened.column.filter;
        tab.customTitle = opened.column.title;
        tab.title = acc ? `${src} @${acc.username}` : src;
        tab.notes = opened.notes;
        tab.notifications = opened.notifications;
        tab.selectedNoteId = null;
        // 旧定義のギャップは新しい一覧と無関係。新定義で出たギャップは stream イベントが立て直す(Issue #456)。
        tab.gapMarker = null;
        tab.state = "connecting";
      }
      this.#captureInitial(tabId, opened.notes);
      this.#log("success", t("log_tab_updated", { name: opened.column.title || kindLabel(kind) }));
    } finally {
      this.#holding.delete(tabId);
      this.#flushPending(tabId);
    }
  }

  async validateFilter(filter: FilterQuery): Promise<string | null> {
    const r = await commands.validateFilter(filter);
    return r.status === "ok" ? null : formatError(r.error);
  }

  /// エキスパートモード(TQL複数ソース)の `from ... where ...` 全文の構文検証のみ。
  /// list/antenna/channel の id 存在確認や user acct 解決は行わない。
  async validateTqlQuery(text: string): Promise<string | null> {
    const r = await commands.validateTqlQuery(text);
    return r.status === "ok" ? null : formatError(r.error);
  }

  /// TQL入力補完。エラーは返さない(Rust側でVec::new()に握りつぶし済み)。
  async tqlComplete(text: string, cursor: number, mode: TqlEditMode): Promise<TqlCompletionItem[]> {
    return commands.tqlComplete(text, cursor, mode);
  }

  async fetchUserLists(accountId: string) {
    try {
      return await unwrapAcc(accountId, commands.listUserLists(accountId));
    } catch (e) {
      this.#logFailure(e);
      throw e;
    }
  }

  async fetchAntennas(accountId: string) {
    try {
      return await unwrapAcc(accountId, commands.listAntennas(accountId));
    } catch (e) {
      this.#logFailure(e);
      throw e;
    }
  }

  async fetchChannels(accountId: string) {
    try {
      return await unwrapAcc(accountId, commands.listChannels(accountId));
    } catch (e) {
      this.#logFailure(e);
      throw e;
    }
  }

  /// acct（@user@host）から userId を解決する。
  async resolveUser(accountId: string, acct: string) {
    try {
      return await unwrapAcc(accountId, commands.resolveUserAcct(accountId, acct));
    } catch (e) {
      this.#logFailure(e);
      throw e;
    }
  }

  /// プロフィールモーダル用: acct（@user@host）から userId を解決する。resolveUser と異なり
  /// this.#fail()（バナー表示）は呼ばない。ProfileModal は自前のエラー表示を持つため。
  async resolveUserSilently(accountId: string, acct: string) {
    try {
      return await unwrapAcc(accountId, commands.resolveUserAcct(accountId, acct));
    } catch (e) {
      this.#logFailure(e);
      throw e;
    }
  }

  // 以下6メソッドは呼び出し元(ProfileModal/FollowListModal)が自前のエラー表示を持つため、
  // resolveUser等と異なり this.#fail()（バナー表示）は呼ばない。Backstageへの記録はしつつ、
  // 失敗はそのまま呼び出し元へ伝播させ、表示はコンポーネント内のエラーUIのみに一本化する。

  /// プロフィールモーダル用: ユーザー詳細(bio/バナー/フォロー関係)を取得する。
  async getUserProfile(accountId: string, userId: string) {
    try {
      return await unwrapAcc(accountId, commands.getUserProfile(accountId, userId));
    } catch (e) {
      this.#logFailure(e);
      throw e;
    }
  }

  /// フォローする。
  async followUser(accountId: string, userId: string) {
    try {
      await unwrapAcc(accountId, commands.followUser(accountId, userId));
    } catch (e) {
      this.#logFailure(e);
      throw e;
    }
  }

  /// フォロー解除する。
  async unfollowUser(accountId: string, userId: string) {
    try {
      await unwrapAcc(accountId, commands.unfollowUser(accountId, userId));
    } catch (e) {
      this.#logFailure(e);
      throw e;
    }
  }

  /// ユーザーをミュートする(期間指定。Issue #545)。ミュート集合の再取得は Rust 側で済んでいる。
  /// 再取得の結果に含まれる次の期限で、期限切れの再同期タイマーを張る。
  async muteUser(accountId: string, userId: string, period: MutePeriod) {
    const seq = this.#beginMuteSync(accountId);
    try {
      const result = await unwrapAcc(accountId, commands.muteUser(accountId, userId, period));
      if (result) this.#applyMuteSync(accountId, seq, result.nextExpiryAt);
    } catch (e) {
      this.#logFailure(e);
      throw e;
    }
  }

  /// ユーザーのミュートを解除する。`muteUser` と同様に、再取得の結果でタイマーを張り直す。
  async unmuteUser(accountId: string, userId: string) {
    const seq = this.#beginMuteSync(accountId);
    try {
      const result = await unwrapAcc(accountId, commands.unmuteUser(accountId, userId));
      if (result) this.#applyMuteSync(accountId, seq, result.nextExpiryAt);
    } catch (e) {
      this.#logFailure(e);
      throw e;
    }
  }

  /// ユーザーをブロックする(Issue #546)。ブロックも「表示を抑制する集合」に入るので、`muteUser` と同様に
  /// 再取得の結果でタイマーを張り直す。
  async blockUser(accountId: string, userId: string) {
    const seq = this.#beginMuteSync(accountId);
    try {
      const result = await unwrapAcc(accountId, commands.blockUser(accountId, userId));
      if (result) this.#applyMuteSync(accountId, seq, result.nextExpiryAt);
    } catch (e) {
      this.#logFailure(e);
      throw e;
    }
  }

  /// ユーザーのブロックを解除する。`blockUser` と同様。
  async unblockUser(accountId: string, userId: string) {
    const seq = this.#beginMuteSync(accountId);
    try {
      const result = await unwrapAcc(accountId, commands.unblockUser(accountId, userId));
      if (result) this.#applyMuteSync(accountId, seq, result.nextExpiryAt);
    } catch (e) {
      this.#logFailure(e);
      throw e;
    }
  }

  /// ユーザーのリノートをミュートする(Issue #546)。サーバー側で除外されるので、再同期はしない。
  async renoteMuteUser(accountId: string, userId: string) {
    try {
      await unwrapAcc(accountId, commands.renoteMuteUser(accountId, userId));
    } catch (e) {
      this.#logFailure(e);
      throw e;
    }
  }

  /// ユーザーのリノートミュートを解除する。
  async unrenoteMuteUser(accountId: string, userId: string) {
    try {
      await unwrapAcc(accountId, commands.unrenoteMuteUser(accountId, userId));
    } catch (e) {
      this.#logFailure(e);
      throw e;
    }
  }

  /// ユーザーを通報する。コメントは必須(Rust 側でも検証する)。
  async reportUser(accountId: string, userId: string, comment: string) {
    try {
      await unwrapAcc(accountId, commands.reportUser(accountId, userId, comment));
    } catch (e) {
      this.#logFailure(e);
      throw e;
    }
  }

  /// 自分のリスト一覧と、`userId` が各リストに入っているか。
  async listUserListsWithMembership(accountId: string, userId: string): Promise<UserListMembership[]> {
    try {
      return await unwrapAcc(accountId, commands.listUserListsWithMembership(accountId, userId));
    } catch (e) {
      this.#logFailure(e);
      throw e;
    }
  }

  /// リストにユーザーを追加する。
  async addUserToList(accountId: string, listId: string, userId: string) {
    try {
      await unwrapAcc(accountId, commands.addUserToList(accountId, listId, userId));
    } catch (e) {
      this.#logFailure(e);
      throw e;
    }
  }

  /// リストからユーザーを外す。
  async removeUserFromList(accountId: string, listId: string, userId: string) {
    try {
      await unwrapAcc(accountId, commands.removeUserFromList(accountId, listId, userId));
    } catch (e) {
      this.#logFailure(e);
      throw e;
    }
  }

  /// プロフィールモーダルに埋め込むノート一覧。
  async getUserNotes(accountId: string, userId: string, untilId?: string) {
    try {
      return await unwrapAcc(accountId, commands.getUserNotes(accountId, userId, untilId ?? null));
    } catch (e) {
      this.#logFailure(e);
      throw e;
    }
  }

  /// フォロワー一覧。
  async getUserFollowers(accountId: string, userId: string, untilId?: string) {
    try {
      return await unwrapAcc(accountId, commands.getUserFollowers(accountId, userId, untilId ?? null));
    } catch (e) {
      this.#logFailure(e);
      throw e;
    }
  }

  /// フォロー中一覧。
  async getUserFollowing(accountId: string, userId: string, untilId?: string) {
    try {
      return await unwrapAcc(accountId, commands.getUserFollowing(accountId, userId, untilId ?? null));
    } catch (e) {
      this.#logFailure(e);
      throw e;
    }
  }

  /// 検索モーダル(Issue #248)用: 特定カラムに紐づかないキャッシュDB検索。
  /// 呼び出し元(SearchModal)が自前のエラー表示を持つため this.#fail()（バナー表示）は呼ばない。
  async searchCacheNotes(accountId: string, filter: FilterQuery, untilId?: string, limit = 20) {
    try {
      return await unwrapAcc(
        accountId,
        commands.searchCacheNotes(accountId, filter, untilId ?? null, limit),
      );
    } catch (e) {
      this.#logFailure(e);
      throw e;
    }
  }

  /// 検索モーダル(Issue #430)用: サーバー(Misskey notes/search)検索。日時は秒(unix epoch)で渡す。
  /// 呼び出し元(SearchModal)が自前のエラー表示を持つため this.#fail()（バナー表示）は呼ばない。
  async searchServerNotes(
    accountId: string,
    params: { query: string; acct?: string; host?: string; sinceDate?: number; untilDate?: number },
    untilId?: string,
    limit = 20,
  ) {
    try {
      return await unwrapAcc(
        accountId,
        commands.searchServerNotes(
          accountId,
          params.query,
          params.acct ?? null,
          params.host ?? null,
          params.sinceDate ?? null,
          params.untilDate ?? null,
          untilId ?? null,
          limit,
        ),
      );
    } catch (e) {
      this.#logFailure(e);
      throw e;
    }
  }

  /// 検索モーダル(Issue #430)用: アカウントの接続先サーバーが対応する検索機能。
  async getSearchCapabilities(accountId: string) {
    try {
      return await unwrapAcc(accountId, commands.getSearchCapabilities(accountId));
    } catch (e) {
      this.#logFailure(e);
      throw e;
    }
  }

  /// 予約投稿(Issue #60)に対応するサーバーか。取得に失敗しても非対応(false)にし、
  /// ComposeBar を開くたびに誤ってエラーモーダルを出さないよう #logFailure は呼ばない。
  async getScheduleCapabilities(accountId: string): Promise<ScheduleCapabilities> {
    try {
      return (await unwrapAcc(accountId, commands.getScheduleCapabilities(accountId))) ?? { available: false };
    } catch {
      return { available: false };
    }
  }

  /// NoteMenu の「翻訳」項目を出すか(Issue #440)。取得に失敗しても翻訳が使えない扱い(false)にし、
  /// メニューを開くたびに誤ってエラーモーダルを出さないよう #logFailure も呼ばない。
  async getTranslatorAvailable(accountId: string): Promise<boolean> {
    try {
      return await unwrapAcc(accountId, commands.getTranslatorAvailable(accountId));
    } catch {
      return false;
    }
  }

  /// ノートを翻訳する(Issue #440、#603)。結果なしは null。`text` はローカル翻訳が使う本文
  /// (サーバー翻訳は使わない)。失敗は throw するだけで、エラーモーダルは出さない
  /// (NoteCard の翻訳ブロックがインラインで表示するため)。
  async translateNote(accountId: string, noteId: string, text: string) {
    return await unwrapAcc(accountId, commands.translateNote(accountId, noteId, text));
  }

  /// 通知設定を保存。desktop を有効化したら権限を要求する。
  async setNotify(config: NotifyConfig) {
    if (config.desktop && !(await isPermissionGranted())) {
      const p = await requestPermission();
      if (p !== "granted") config = { ...config, desktop: false };
    }
    await unwrap(commands.setNotify(config));
    this.notify = config;
    prewarmSoundChoice(config.soundChoice ?? "");
    this.#log("info", t("log_notify_saved"));
  }

  #uiPrefsQueue: Promise<void> = Promise.resolve();

  /// 表示設定（テーマ・既定カラム幅・フォント）を保存し、即時反映する(Issue #614)。
  /// 保存は呼び出し順に 1 件ずつ実行し、実行時点の最新の `this.ui` に `patch` をマージして送る。
  /// `commands.setUiPrefs` は全量置換なので、呼び出し時点のスナップショット(`{...app.ui, 変更分}`)を
  /// 送ると、IPC の往復中に始まった別の保存を消してしまう。
  updateUiPrefs(patch: UiPrefsPatch): Promise<void> {
    return this.#enqueueUiPrefs(patch, true);
  }

  /// `applyEffects` が偽なら、保存と `this.ui` の更新だけを行う(キー割り当て・絵文字の更新が、
  /// 背景やテーマの再適用とログを出さない現状の挙動を保つため)。
  #enqueueUiPrefs(patch: UiPrefsPatch, applyEffects: boolean): Promise<void> {
    const run = async () => {
      const delta = typeof patch === "function" ? patch(this.ui) : patch;
      if (Object.keys(delta).length === 0) return;
      const prefs: UiPrefs = { ...this.ui, ...delta };
      await unwrap(commands.setUiPrefs(prefs));
      this.ui = {
        ...prefs,
        keymap: prefs.keymap ?? {},
        fontFamily: prefs.fontFamily ?? "",
        backgroundKind: prefs.backgroundKind ?? null,
        backgroundPath: prefs.backgroundPath ?? null,
        backgroundDim: prefs.backgroundDim ?? 0,
        backgroundBlur: prefs.backgroundBlur ?? 0,
        columnOpacity: prefs.columnOpacity ?? 100,
        pinnedEmojis: prefs.pinnedEmojis ?? DEFAULT_PINNED_EMOJIS,
        recentEmojis: prefs.recentEmojis ?? [],
        defaultAccountId: prefs.defaultAccountId ?? "",
        emojiStyle: prefs.emojiStyle ?? "twemoji",
        gapFillLimit: prefs.gapFillLimit ?? 200,
        customThemes: prefs.customThemes ?? [],
        codeHighlightTheme: prefs.codeHighlightTheme ?? "auto",
        customSyntaxThemes: prefs.customSyntaxThemes ?? [],
        mediaThumbnailHeight: prefs.mediaThumbnailHeight ?? 200,
        noteCacheLimit: prefs.noteCacheLimit ?? 10000,
        noteCacheMaxAgeDays: prefs.noteCacheMaxAgeDays ?? 0,
        noteCacheMaxSizeMb: prefs.noteCacheMaxSizeMb ?? 0,
        avatarRadius: prefs.avatarRadius ?? 20,
        uiScale: normalizeUiScale(prefs.uiScale),
        customCss: prefs.customCss ?? "",
        uiLanguage: prefs.uiLanguage ?? "auto",
      };
      // 待たない。言語の取得が遅くても、テーマやフォントの反映を止めない。
      if ("uiLanguage" in delta) void refreshLocale();
      if (!applyEffects) return;
      this.#applyTheme(prefs.theme);
      this.#applySyntaxTheme(prefs.codeHighlightTheme ?? "auto", this.ui.customSyntaxThemes ?? []);
      this.#applyFont(prefs.fontFamily ?? "");
      this.#applyBackground(this.ui);
      this.#applyAvatarRadius(this.ui.avatarRadius ?? 20);
      this.#applyUiScale(this.ui.uiScale);
      this.#applyMediaThumbnailHeight(this.ui.mediaThumbnailHeight ?? 200);
      this.#applyCustomCss();
      this.#log("info", t("log_ui_saved"));
    };
    const result = this.#uiPrefsQueue.then(run);
    // 失敗は呼び出し元にだけ返し、後続の保存は止めない。
    this.#uiPrefsQueue = result.catch(() => {});
    return result;
  }

  /// 既定アカウントの id。未設定/削除済みならアカウント一覧の先頭にフォールバック。
  defaultAccountId(): string {
    const id = this.ui.defaultAccountId;
    if (id && this.accounts.some((a) => a.id === id)) return id;
    return this.accounts[0]?.id ?? "";
  }

  /// 実効UIモード(投稿モーダル+FABのモバイル版か、常時投稿欄のPC版か)。
  /// 設定→表示のuiModeが"auto"ならOS判定(Android/iOS)、それ以外は強制切替する（Issue #51）。
  useMobileUi(): boolean {
    if (this.ui.uiMode === "mobile") return true;
    if (this.ui.uiMode === "desktop") return false;
    return isMobilePlatform;
  }

  /// Unicode絵文字の画像URL（native設定時は null＝生テキストのまま表示）。
  /// 画像はアプリに同梱済み(@misskey-dev/emoji-assets)なのでインスタンス通信は発生しない。
  emojiImageUrl(char: string): string | null {
    return unicodeEmojiUrl(char, (this.ui.emojiStyle as EmojiStyle) ?? "twemoji");
  }

  /// 画像/動画ファイルを選んで backgrounds/ へコピーする（保存は updateUiPrefs で）。
  /// 戻り値は種類とコピー後の絶対パス。旧ファイルの削除は行わない(未保存で閉じた場合に
  /// 備えて残しておき、起動時のGCでまとめて掃除する。Issue #46 I1)。
  async pickBackgroundMedia(): Promise<{ kind: "image" | "video"; absolutePath: string } | null> {
    const media = await unwrap(commands.pickBackgroundMedia());
    return media ? { kind: media.kind, absolutePath: media.absolutePath } : null;
  }

  /// キーバインドの上書きを保存（他の表示設定は据え置き）。
  async setKeymap(overrides: Record<string, string>) {
    await this.#enqueueUiPrefs({ keymap: overrides }, false);
    this.#log("info", t("log_keys_saved"));
  }

  /// リアクションピッカーのピン留め絵文字リストを丸ごと差し替える（Issue #19、設定→リアクションで編集）。
  /// key は Unicode絵文字はそのまま、カスタム絵文字は ":name:" 形式。
  async setPinnedEmojis(list: string[]) {
    await this.#enqueueUiPrefs({ pinnedEmojis: list }, false);
  }

  /// リアクションピッカーで絵文字を使ったことを記録する（Issue #108）。
  /// キーは pinnedEmojis と同じ形式（カスタム絵文字はホスト付き ":name@host:"）で渡すこと。
  async recordEmojiUsage(key: string) {
    await this.#enqueueUiPrefs(
      (cur) => ({ recentEmojis: withRecentEmojiUsage(cur.recentEmojis ?? [], key) }),
      false,
    );
  }

  /// テーマ(auto/light/dark)またはプリセット/カスタムテーマの配色を <html> に反映する。
  #applyTheme(theme: string) {
    const root = document.documentElement;
    root.classList.remove("light", "dark");

    if (this.#themeMediaCleanup) {
      this.#themeMediaCleanup();
      this.#themeMediaCleanup = null;
    }

    if (theme === "light" || theme === "dark") {
      root.classList.add(theme);
    } else if (theme === "auto") {
      // Tailwindの `@custom-variant dark (&:is(.dark *));` はクラスの有無で判定するため、
      // CSS変数側(@media prefers-color-scheme)とは別に、OSがdark選好のときだけ明示的に
      // .dark を付与する（light側はクラスなしがデフォルトなので付与しない）。
      // OS設定がライブで変わるケースにも追従できるよう change イベントも購読する。
      const mql = window.matchMedia("(prefers-color-scheme: dark)");
      const sync = () => root.classList.toggle("dark", mql.matches);
      sync();
      mql.addEventListener("change", sync);
      this.#themeMediaCleanup = () => mql.removeEventListener("change", sync);
    }

    const presetId = parseThemeRef(theme, "preset:");
    const customId = parseThemeRef(theme, "custom:");
    if (presetId) {
      applyThemeColors(findPreset(presetId)?.colors ?? null);
      return;
    }
    if (customId) {
      const found = (this.ui.customThemes ?? []).find((t) => t.id === customId);
      if (found) {
        applyThemeColors(found.colors);
      } else {
        // 選択中のカスタムテーマが削除済み: auto にフォールバックして保存し直す
        applyThemeColors(null);
        void this.updateUiPrefs((cur) => (cur.theme === theme ? { theme: "auto" } : {}));
      }
      return;
    }
    applyThemeColors(null);
  }

  /// codeHighlightTheme("auto"/"shiki:<id>"/"custom:<id>")のうち "custom:<id>" の場合のみ
  /// 対応する CustomSyntaxTheme の配色を <html> に反映する。それ以外は解除する
  /// （shikiが実色をベタ書き、または auto はデュアルテーマCSSで切り替わるため）。
  #applySyntaxTheme(codeHighlightTheme: string, customSyntaxThemes: CustomSyntaxTheme[]) {
    const customId = parseThemeRef(codeHighlightTheme, "custom:");
    if (customId) {
      const found = customSyntaxThemes.find((t) => t.id === customId);
      if (found) {
        applySyntaxColors(found);
        return;
      }
      // 選択中のカスタムシンタックステーマが削除済み: autoにフォールバックして保存し直す
      applySyntaxColors(null);
      void this.updateUiPrefs((cur) =>
        cur.codeHighlightTheme === codeHighlightTheme ? { codeHighlightTheme: "auto" } : {},
      );
      return;
    }
    applySyntaxColors(null);
  }

  /// --font-family を <html> に反映（CSS font-family 値をそのまま渡す）。
  /// 空文字なら未設定に戻し、app.css の既定フォントスタックへフォールバックさせる。
  #applyFont(fontFamily: string) {
    const root = document.documentElement;
    if (fontFamily.trim()) {
      root.style.setProperty("--font-family", fontFamily);
    } else {
      root.style.removeProperty("--font-family");
    }
  }

  /// 背景メディア(画像/動画)/オーバーレイ/カラム不透明度を <html> と <video> に反映する。
  #applyBackground(
    prefs: Pick<
      UiPrefs,
      | "backgroundKind"
      | "backgroundPath"
      | "backgroundDim"
      | "backgroundBlur"
      | "columnOpacity"
      | "backgroundFitMode"
      | "backgroundPosition"
    >,
  ) {
    const root = document.documentElement;
    const kind = prefs.backgroundKind ?? null;
    const path = prefs.backgroundPath ?? "";
    // Tileは動画では意味を持たないため、動画のときはcoverへフォールバックする。
    const rawFitMode = prefs.backgroundFitMode ?? "cover";
    const fitMode = kind === "video" && rawFitMode === "tile" ? "cover" : rawFitMode;

    if (kind === "video" && path) {
      root.style.removeProperty("--bg-image");
      this.#releaseBackgroundImage();
      if (!this.#bgVideoEl) {
        const v = document.createElement("video");
        v.autoplay = true;
        v.loop = true;
        v.muted = true;
        v.playsInline = true;
        v.className = "bg-video";
        document.body.prepend(v);
        this.#bgVideoEl = v;
      }
      if (this.#bgVideoSourcePath !== path) void this.#loadBackgroundVideoBlob(path);
      this.#bgVideoEl.style.display = "";
      this.#bgVideoEl.play().catch(() => {});
      const objectFit =
        BACKGROUND_FIT_MODE_OBJECT_FIT[fitMode as keyof typeof BACKGROUND_FIT_MODE_OBJECT_FIT] ?? "cover";
      this.#bgVideoEl.style.objectFit = objectFit;
      this.#bgVideoEl.style.filter = `blur(${prefs.backgroundBlur ?? 0}px)`;
    } else {
      if (this.#bgVideoEl) {
        this.#bgVideoEl.style.display = "none";
        this.#bgVideoEl.pause();
      }
      if (kind === "image" && path) {
        if (this.#bgImageSourcePath !== path) void this.#loadBackgroundImageBlob(path);
      } else {
        root.style.removeProperty("--bg-image");
        this.#releaseBackgroundImage();
      }
    }

    root.style.setProperty("--bg-dim", String((prefs.backgroundDim ?? 0) / 100));
    root.style.setProperty("--bg-blur", `${prefs.backgroundBlur ?? 0}px`);
    root.style.setProperty("--column-opacity", `${prefs.columnOpacity ?? 100}%`);
    const [bgSize, bgRepeat] = BACKGROUND_FIT_MODE_CSS[fitMode] ?? BACKGROUND_FIT_MODE_CSS.cover;
    root.style.setProperty("--bg-size", bgSize);
    root.style.setProperty("--bg-repeat", bgRepeat);
    const bgPosition = BACKGROUND_POSITION_CSS[prefs.backgroundPosition ?? "center"] ??
      BACKGROUND_POSITION_CSS.center;
    root.style.setProperty("--bg-position", bgPosition);
    if (this.#bgVideoEl) this.#bgVideoEl.style.objectPosition = bgPosition;
  }

  /// 背景動画のsrcをasset://ではなくblob: URLで設定する。
  /// WebKitGTK(GStreamerバックエンド)の<video>要素はTauriのasset://カスタムURIスキームを
  /// 直接解釈できず、`MEDIA_ERR_SRC_NOT_SUPPORTED`で読み込みに失敗する
  /// (fetch()等のページ側リソースローダー経由では正常に取得できるにもかかわらず)。
  /// そのため一度fetch()でBlobとして取得し、URL.createObjectURL()のblob: URLを<video src>に
  /// 使う。#applyBackgroundは同期関数なので、この非同期処理はfire-and-forgetで呼ばれる。
  async #loadBackgroundVideoBlob(path: string) {
    try {
      const res = await fetch(convertFileSrc(path));
      if (!res.ok) throw new Error(`status ${res.status}`);
      const blob = await res.blob();
      // fetch中に別の背景に切り替えられていたら、古いレスポンスの反映は捨てる。
      if (this.ui.backgroundPath !== path || this.ui.backgroundKind !== "video" || !this.#bgVideoEl) {
        return;
      }
      const blobUrl = URL.createObjectURL(blob);
      if (this.#bgVideoBlobUrl) URL.revokeObjectURL(this.#bgVideoBlobUrl);
      this.#bgVideoBlobUrl = blobUrl;
      this.#bgVideoSourcePath = path;
      this.#bgVideoEl.src = blobUrl;
    } catch (e) {
      this.#log("warn", t("log_bg_video_failed", { error: String(e) }));
    }
  }

  /// 背景画像のblob: URLと取得済みパスの記録を破棄する。
  #releaseBackgroundImage() {
    if (this.#bgImageBlobUrl) {
      URL.revokeObjectURL(this.#bgImageBlobUrl);
      this.#bgImageBlobUrl = null;
    }
    this.#bgImageSourcePath = null;
  }

  /// 背景画像をasset://ではなくblob: URLで --bg-image に設定する。
  /// devビルド(httpオリジン)ではasset://をCSSのbackground-imageから直接読めず画像が表示されないため、
  /// fetch()で取得したBlobのblob: URLを使う(loadAssetBlobUrl参照)。
  /// #applyBackgroundは同期関数なので、この非同期処理はfire-and-forgetで呼ばれる。
  async #loadBackgroundImageBlob(path: string) {
    this.#bgImageSourcePath = path;
    try {
      const blobUrl = await loadAssetBlobUrl(path);
      // 取得中に別の背景へ切り替えられていたら、古いレスポンスの反映は捨てる。
      if (this.#bgImageSourcePath !== path) {
        URL.revokeObjectURL(blobUrl);
        return;
      }
      if (this.#bgImageBlobUrl) URL.revokeObjectURL(this.#bgImageBlobUrl);
      this.#bgImageBlobUrl = blobUrl;
      document.documentElement.style.setProperty("--bg-image", `url("${blobUrl}")`);
    } catch (e) {
      // 失敗を記録に残すと再試行されなくなるため、まだ自分のパスなら記録を戻す。
      if (this.#bgImageSourcePath === path) this.#bgImageSourcePath = null;
      this.#log("warn", t("log_bg_image_failed", { error: String(e) }));
    }
  }

  /// メディアサムネイルの高さ上限を <html> に反映する（ノートを詰めたい人は小さく、
  /// 大きく見たい人は大きくできるように設定可能にしてある）。
  #applyMediaThumbnailHeight(px: number) {
    document.documentElement.style.setProperty("--media-thumbnail-height", `${px}px`);
  }

  /// アバター画像の角丸を <html> に反映する（0=直角 〜 100=真円、%。Issue #94）。
  /// 保存済み値が範囲外(不正な手動編集等)でもCSSが壊れないよう 0〜100 にクランプする。
  #applyAvatarRadius(pct: number) {
    const clamped = Math.min(100, Math.max(0, pct));
    document.documentElement.style.setProperty("--avatar-radius", `${clamped}%`);
  }

  /// UI全体のスケールを反映する（Issue #40, #425）。デスクトップは WebView のズーム、Android はメタビューポート。
  /// 未対応環境などで失敗しても、設定の保存や他の反映を止めないよう警告ログだけ残す。
  /// 直前に適用した倍率と同じなら何もしない（テーマ等の保存のたびに setZoom の IPC を往復させない）。
  /// 失敗したら記録を戻し、次の保存で再試行する。
  #appliedUiScale: number | null = null;
  #applyUiScale(scale: number | undefined) {
    const normalized = normalizeUiScale(scale);
    if (this.#appliedUiScale === normalized) return;
    this.#appliedUiScale = normalized;
    applyUiScale(normalized).catch((e) => {
      if (this.#appliedUiScale === normalized) this.#appliedUiScale = null;
      this.#log("warn", t("log_ui_scale_failed", { error: formatError(e) }));
    });
  }

  /// カスタムCSSを <head> の <style> に反映する（Issue #93）。セーフモード中は適用しない。
  #applyCustomCss() {
    applyCustomCss(this.ui.customCss ?? "", this.safeMode);
  }

  // OS通知/音を出した通知IDを覚えておき、複数カラムからの重複配信を1回に抑える。
  #notified = new RecentIds(500);
  #markNotified(id: string): boolean {
    return this.#notified.mark(id);
  }
  // 読み上げを依頼したノートIDを覚えておく(Issue #625)。通知音と枠を共有しない: どちらの重複排除の窓も、
  // 相手に食われず 500 件ぶんある。
  #spoken = new RecentIds(500);
  #markSpoken(id: string): boolean {
    return this.#spoken.mark(id);
  }

  /// このタブで実際に鳴らす通知音を決める。タブ側の選択があればそれを優先し、
  /// 無ければ設定→通知のグローバル選択を継承する（どちらも空なら既定=beep）。
  #resolveSoundChoice(tab: TabView): string {
    return tab.notifySoundChoice || this.notify.soundChoice || "";
  }

  /// 通知音を鳴らす。MML の生成に失敗して beep で代替した場合は、理由をデバッグログに残す。
  #playTabSound(tab: TabView) {
    playNotifySound(this.#resolveSoundChoice(tab), (e) =>
      this.#logDebug(t("log_sound_fallback", { error: String(e) })),
    );
  }

  async #osNotify(n: Notification) {
    const actor = n.user ? (n.user.name ?? n.user.username) : "";
    const title = notifTitle(n.type, actor);
    const body = n.note?.text ?? (n.reaction ?? "");
    await this.#osNotifyRaw(title || t("lib_notify_title_fallback"), body);
  }

  /// タブ(通知種別以外)に新着ノートが届いたときのOS通知。
  async #osNotifyNote(tab: TabView, note: Note) {
    const actor = note.user.name ?? note.user.username;
    const title = t("lib_notify_note_title", { actor, tab: tabName(tab) });
    const body = note.text ?? (note.cw ? `CW: ${note.cw}` : note.files.length > 0 ? t("lib_notify_note_attachment") : "");
    await this.#osNotifyRaw(title, body);
  }

  async #osNotifyRaw(title: string, body: string) {
    try {
      if (!(await isPermissionGranted())) return;
      sendNotification({ title, body });
    } catch {
      // 通知失敗は無視
    }
  }

  /// NG 設定を保存し、表示中の該当ノートも即座に取り除く。
  async setMute(config: MuteConfig) {
    await unwrap(commands.setMute(config));
    this.mute = config;
    for (const t of this.#allTabs()) {
      t.notes = t.notes
        .filter((n) => !isMuted(n, config))
        .map((n) => stripMutedReply(n, config));
      t.notifications = t.notifications.map((x) => {
        if (!x.note) return x;
        const stripped = stripMutedReply(x.note, config);
        return stripped === x.note ? x : { ...x, note: stripped };
      });
    }
    this.#log("info", t("log_mute_saved"));
  }

  async loadMore(tabId: string) {
    const tab = this.#findTab(tabId);
    if (!tab || tab.loadingMore) return;
    tab.loadingMore = true;
    try {
      if (tab.kind.type === "notifications") {
        if (tab.notifications.length === 0) return;
        const oldest = tab.notifications[tab.notifications.length - 1].id;
        const epoch = tab.epoch;
        const older = await unwrap(commands.fetchNotificationsBackfill(tab.id, oldest));
        // 取得中に updateColumn で内容が差し替わっていたら、旧定義の結果は捨てる(Issue #456)。
        if (tab.epoch !== epoch) return;
        const known = new Set(tab.notifications.map((n) => n.id));
        // MAX_NOTES で切り捨てない(Issue #239)。
        // slice(0, MAX_NOTES)(先頭=新しい方を残す)だと今取得した古い方がその場で
        // 切り捨てられ oldest カーソルが前進せず遡れなくなる。かといって
        // slice(-MAX_NOTES)(末尾=古い方を残す)にすると、今度は先頭(最新)側が
        // 切り捨てられ、一番上へスクロールしても最新に見えなくなる。
        // MAX_NOTESはライブ配信での無制限な蓄積を防ぐためのもの(仮想化-lite)で、
        // ユーザが明示的に要求したbackfillの結果には適用しない。
        tab.notifications = [...tab.notifications, ...older.filter((n) => !known.has(n.id))];
      } else {
        if (tab.notes.length === 0) return;
        const oldest = tab.notes[tab.notes.length - 1].id;
        const epoch = tab.epoch;
        const older = await unwrap(commands.fetchBackfill(tab.id, oldest, false));
        // 取得中に updateColumn で内容が差し替わっていたら、旧フィルタの結果は捨てる(Issue #446)。
        if (tab.epoch !== epoch) return;
        const known = new Set(tab.notes.map((n) => n.id));
        const fresh = older.filter((n) => !known.has(n.id));
        // 同上(Issue #239): MAX_NOTESで切り捨てない。
        tab.notes = [...tab.notes, ...fresh];
        // captureInitial 同様に subNote 購読しないと、この先そのノートへの
        // リアクション追加/削除が noteUpdated イベントとして届かず反映されない
        // （Issue #3: リアクションが表示されたりされなかったりする）。
        this.#captureInitial(tab.id, fresh);
      }
    } catch (e) {
      this.#logFailure(e);
    } finally {
      tab.loadingMore = false;
    }
  }

  /// backfill で取得したノートを一覧へ id 降順でマージし、新規分を subNote 購読する。
  /// MAX_NOTES で切り捨てない(Issue #433, #239 と同じ理由)。古い側を切ると、更新後の
  /// gapMarker.boundaryId のノートが一覧から消えてマーカーが描画されなくなる。
  #mergeBackfilled(tab: TabView, fetched: Note[]) {
    const known = new Set(tab.notes.map((n) => n.id));
    const fresh = fetched.filter((n) => !known.has(n.id));
    if (fresh.length === 0) return;
    const merged = [...tab.notes, ...fresh];
    merged.sort((a, b) => (a.id < b.id ? 1 : a.id > b.id ? -1 : 0));
    tab.notes = merged;
    // captureInitial 同様に subNote 購読しないと、この先そのノートへの
    // リアクション追加/削除が noteUpdated イベントとして届かず反映されない(Issue #3)。
    this.#captureInitial(tab.id, fresh);
  }

  /// 起動時ギャップ埋めが打ち切られて残った空白を、ユーザー操作で埋める(Issue #148)。
  /// tab.gapMarker.targetId に到達するまで fetch_backfill を最大 GAP_CONTINUE_MAX_PAGES 回
  /// ループ呼び出しする。到達しなければ gapMarker を最新の境界で更新して残す(再クリック可能)。
  async fillRemainingGap(tabId: string) {
    const tab = this.#findTab(tabId);
    if (!tab || !tab.gapMarker || tab.fillingGap) return;
    tab.fillingGap = true;
    const epoch = tab.epoch;
    const { targetId } = tab.gapMarker;
    let boundaryId = tab.gapMarker.boundaryId;
    try {
      for (let page = 0; page < GAP_CONTINUE_MAX_PAGES; page++) {
        // ギャップ区間 (targetId, boundaryId) は未取得なので、キャッシュ優先を避けて必ずAPIから取る(Issue #427)。
        const fetched = await unwrap(commands.fetchBackfill(tabId, boundaryId, true));
        // 取得中に updateColumn で内容が差し替わっていたら、結果を混ぜず、ギャップマーカーも触らない(Issue #446)。
        if (tab.epoch !== epoch) return;
        if (fetched.length === 0) break;
        this.#mergeBackfilled(tab, fetched);

        if (fetched.some((n) => n.id <= targetId)) {
          if (tab.gapMarker?.targetId === targetId) tab.gapMarker = null;
          return;
        }
        boundaryId = fetched[fetched.length - 1].id;
        if (tab.gapMarker?.targetId === targetId) tab.gapMarker = { boundaryId, targetId };
      }
    } catch (e) {
      this.#failModal(e);
    } finally {
      tab.fillingGap = false;
    }
  }

  /// ノートメニュー「この投稿より前を取得」: 一覧上の `noteId` のノートから、一覧上の次のノートに
  /// 到達するまで(最大 GAP_CONTINUE_MAX_PAGES 回)キャッシュを使わずに過去ページを取得して、穴の位置へ
  /// マージする。穴が無ければ1回の取得で止まる。一覧の最後のノートには到達点が無いので1ページだけ取得する。
  /// 押したノートがギャップマーカーの基準で、埋め切ったらマーカーも消す。
  async fillGapBelow(tabId: string, noteId: string) {
    const tab = this.#findTab(tabId);
    if (!tab || tab.fillingGap) return;
    const index = tab.notes.findIndex((n) => n.id === noteId);
    if (index < 0) return;
    const targetId = tab.notes[index + 1]?.id ?? null;
    tab.fillingGap = true;
    const epoch = tab.epoch;
    let boundaryId = noteId;
    try {
      for (let page = 0; page < GAP_CONTINUE_MAX_PAGES; page++) {
        const fetched = await unwrap(commands.fetchBackfill(tabId, boundaryId, true));
        if (tab.epoch !== epoch) return;
        if (fetched.length === 0) break;
        this.#mergeBackfilled(tab, fetched);

        if (targetId === null) break;
        if (fetched.some((n) => n.id <= targetId)) {
          if (tab.gapMarker?.targetId === targetId) tab.gapMarker = null;
          break;
        }
        boundaryId = fetched[fetched.length - 1].id;
      }
    } catch (e) {
      this.#failModal(e);
    } finally {
      tab.fillingGap = false;
    }
  }

  /// タブを閉じる。グループが空になったらグループも消す。空グループが消えた結果
  /// ペイン分割ツリーが畳まれることがあるため(Issue #31)、paneRootも取り直す。
  async closeTab(tabId: string) {
    const paneRoot = await this.#queuePaneWrite(async () => {
      await unwrap(commands.closeColumn(tabId));
      return await unwrap(commands.loadPaneLayout());
    });
    this.#connState.delete(tabId);
    this.#pending.close(tabId);
    this.#wasReconnecting.delete(tabId);
    for (const g of this.groups) {
      if (!g.tabs.some((t) => t.id === tabId)) continue;
      g.tabs = g.tabs.filter((t) => t.id !== tabId);
      if (g.activeTabId === tabId) g.activeTabId = g.tabs[0]?.id ?? "";
    }
    this.groups = this.groups.filter((g) => g.tabs.length > 0);
    this.paneRoot = paneRoot;
    if (this.groups.length > 0 && !this.groups.some((g) => g.id === this.focusedGroupId)) {
      this.focusedGroupId = this.groups[0].id;
    }
    this.#log("info", t("log_tab_closed"));
  }

  // ---- Phase 3: 投稿・リアクション ----

  openCompose(
    accountId: string,
    opts: { replyTo?: Note; quoteOf?: Note; text?: string; files?: GrantedFile[] } = {},
  ) {
    this.compose = { accountId, ...opts };
    // モバイル版UIは投稿欄がモーダル内にしか無いため、シグナルを消費できるよう先に開いておく
    // (PC版は常時表示なので不要)。isMobilePlatform(OS生判定)ではなく実効UIモード
    // (設定→表示のuiModeで上書き可能。Issue #51)で判定する。
    if (this.useMobileUi()) this.showComposeModal = true;
  }

  async postNote(accountId: string, draft: NoteDraft) {
    try {
      await unwrapAcc(accountId, commands.postNote(accountId, draft));
      this.#log("success", t("log_posted"));
    } catch (e) {
      this.#logFailure(e);
      throw e;
    }
  }

  /// 予約投稿(Issue #60)。`scheduledAt` は epoch 秒。
  async scheduleNote(accountId: string, draft: NoteDraft, scheduledAt: number) {
    try {
      await unwrapAcc(accountId, commands.scheduleNote(accountId, draft, scheduledAt));
      this.#log("success", t("log_scheduled"));
    } catch (e) {
      this.#logFailure(e);
      throw e;
    }
  }

  /// クライアント側(ローカル)予約(Issue #60 B)。`scheduledAt` は epoch 秒。
  /// サーバーが予約に対応していないアカウント用。tsumugi が起動している間だけ投稿される。
  async scheduleNoteLocal(accountId: string, input: DraftInput, scheduledAt: number) {
    try {
      await unwrapAcc(accountId, commands.scheduleNoteLocal(accountId, input, scheduledAt));
      this.#log("success", t("log_scheduled_local"));
    } catch (e) {
      this.#logFailure(e);
      throw e;
    }
  }

  async renote(accountId: string, noteId: string, visibility: VisibilityInput = "public") {
    try {
      await unwrapAcc(accountId, commands.renote(accountId, noteId, visibility));
      this.#log("success", t("log_renoted"));
    } catch (e) {
      this.#failModal(e);
    }
  }

  async deleteNote(accountId: string, noteId: string) {
    try {
      await unwrapAcc(accountId, commands.deleteNoteCmd(accountId, noteId));
      for (const t of this.#allTabs()) t.notes = t.notes.filter((n) => n.id !== noteId);
      this.#log("info", t("log_note_deleted"));
    } catch (e) {
      this.#logFailure(e);
      throw e;
    }
  }

  #emojiLoads = new Map<string, Promise<EmojiDef[]>>();
  async loadEmojis(accountId: string): Promise<EmojiDef[]> {
    if (this.emojis[accountId]) return this.emojis[accountId];
    // 同一アカウントの並行呼び出しは1リクエストに集約する
    const inflight = this.#emojiLoads.get(accountId);
    if (inflight) return inflight;
    const p = unwrap(commands.listCustomEmojis(accountId))
      .then((list) => {
        this.emojis = { ...this.emojis, [accountId]: list };
        return list;
      })
      .finally(() => this.#emojiLoads.delete(accountId));
    this.#emojiLoads.set(accountId, p);
    return p;
  }

  /// アカウント（＝閲覧インスタンス）のローカルカスタム絵文字を name->url で返す。
  /// 最近の Misskey はローカル絵文字を note.emojis に含めないため、本文/リアクションの
  /// フォールバックに使う。未ロードなら取得を仕掛けて空を返す（ロード後に再描画される）。
  localEmojiUrls(accountId: string): Record<string, string> {
    const list = this.emojis[accountId];
    if (!list) {
      void this.loadEmojis(accountId).catch(() => {});
      return {};
    }
    const m: Record<string, string> = {};
    for (const e of list) if (!e.host) m[e.name] = e.url;
    return m;
  }

  async toggleReaction(accountId: string, noteId: string, reaction: string, note?: Note) {
    const targets = this.#collectNotes(noteId);
    if (note && !targets.includes(note)) targets.push(note);
    if (targets.length === 0) return;
    const backups = targets.map((n) => snapshotReaction(n));
    const already = targets[0].myReaction;

    if (already === reaction) targets.forEach(removeReaction);
    else targets.forEach((n) => addReaction(n, reaction));

    // 自分の増減で「誰が」一覧が古いままにならないよう、影響するキーのキャッシュを破棄する
    invalidateReactionUsers(accountId, noteId, reaction);
    if (already && already !== reaction) invalidateReactionUsers(accountId, noteId, already);

    try {
      if (already === reaction) {
        await unwrapAcc(accountId, commands.unreact(accountId, noteId));
        this.#log("info", t("log_unreacted"));
      } else {
        if (already) await unwrapAcc(accountId, commands.unreact(accountId, noteId));
        await unwrapAcc(accountId, commands.react(accountId, noteId, reaction));
        this.#log("success", t("log_reacted", { reaction }));
        if (isMobilePlatform && (this.ui.hapticsEnabled ?? true)) vibrate("light");
      }
    } catch (e) {
      backups.forEach(restoreReaction);
      this.#failModal(e);
    }
  }

  async toggleFavorite(accountId: string, noteId: string, note?: Note) {
    const targets = this.#collectNotes(noteId);
    if (note && !targets.includes(note)) targets.push(note);
    if (targets.length === 0) return;
    const backups = targets.map((n) => ({ n, was: n.isFavoritedByMe }));
    const already = targets[0].isFavoritedByMe;
    targets.forEach((n) => (n.isFavoritedByMe = !already));

    try {
      if (already) {
        await unwrapAcc(accountId, commands.unfavoriteNote(accountId, noteId));
        this.#log("info", t("log_unfavorited"));
      } else {
        await unwrapAcc(accountId, commands.favoriteNote(accountId, noteId));
        this.#log("success", t("log_favorited"));
      }
    } catch (e) {
      const staleState = e instanceof Error && (e.message.includes("ALREADY_FAVORITED") || e.message.includes("NOT_FAVORITED"));
      if (staleState) {
        // サーバ側は既に希望の状態。is_favorited_by_me はバックフィルされないため
        // ローカルの表示状態がズレていただけ — 楽観的更新をそのまま確定させる。
        this.#log("info", t("log_favorite_updated"));
        return;
      }
      backups.forEach(({ n, was }) => (n.isFavoritedByMe = was));
      this.#failModal(e);
    }
  }

  async listClips(accountId: string): Promise<Clip[]> {
    try {
      return await unwrapAcc(accountId, commands.listClips(accountId));
    } catch (e) {
      this.#logFailure(e);
      throw e;
    }
  }

  async createClip(accountId: string, name: string): Promise<Clip> {
    try {
      const clip = await unwrapAcc(accountId, commands.createClip(accountId, name));
      this.#log("success", t("log_clip_created", { name: clip.name }));
      return clip;
    } catch (e) {
      this.#logFailure(e);
      throw e;
    }
  }

  async addNoteToClip(accountId: string, clipId: string, noteId: string) {
    try {
      await unwrapAcc(accountId, commands.addNoteToClip(accountId, clipId, noteId));
      this.#log("success", t("log_clip_added"));
    } catch (e) {
      this.#failModal(e);
    }
  }

  async votePoll(accountId: string, noteId: string, choice: number) {
    const targets = this.#collectNotes(noteId).filter((n) => n.poll);
    if (targets.length === 0) return;
    const backups = targets.map((n) => snapshotPoll(n));
    targets.forEach((n) => applyVote(n, choice));

    try {
      await unwrapAcc(accountId, commands.votePoll(accountId, noteId, choice));
      this.#log("success", t("log_voted"));
    } catch (e) {
      backups.forEach(restorePoll);
      this.#failModal(e);
    }
  }

  #collectNotes(noteId: string): Note[] {
    const out: Note[] = [];
    for (const t of this.#allTabs()) {
      for (const n of t.notes) {
        if (n.id === noteId) out.push(n);
        if (n.renote && n.renote.id === noteId) out.push(n.renote);
      }
      for (const notif of t.notifications) {
        const n = notif.note;
        if (!n) continue;
        if (n.id === noteId) out.push(n);
        if (n.renote && n.renote.id === noteId) out.push(n.renote);
      }
    }
    return out;
  }
}

// ---- リアクションのローカル操作（Misskey は 1ユーザ1リアクション） ----

/// キー順に依存しないJSON等価判定。判定できない場合は false 側(=従来の全再取得)に倒れる。
function canonicalJson(v: unknown): string {
  return JSON.stringify(v, (_k, val) =>
    val && typeof val === "object" && !Array.isArray(val)
      ? Object.fromEntries(Object.entries(val).sort(([a], [b]) => (a < b ? -1 : a > b ? 1 : 0)))
      : val,
  );
}

function sameJson(a: unknown, b: unknown): boolean {
  return canonicalJson(a) === canonicalJson(b);
}

function addReaction(n: Note, reaction: string) {
  if (n.myReaction) removeReaction(n);
  n.reactions[reaction] = (n.reactions[reaction] ?? 0) + 1;
  n.myReaction = reaction;
  n.reactionCount += 1;
}
function removeReaction(n: Note) {
  const cur = n.myReaction;
  if (!cur) return;
  const next = (n.reactions[cur] ?? 1) - 1;
  if (next <= 0) delete n.reactions[cur];
  else n.reactions[cur] = next;
  n.reactionCount = Math.max(0, n.reactionCount - 1);
  n.myReaction = null;
}
/// 自分のアカウントによる reacted/unreacted イベントを反映する(他クライアント由来を含む。Issue #28)。
/// tsumugi 自身の操作は楽観更新で反映済みなので、myReaction との一致で冪等に扱い二重加算/減算を防ぐ。
export function applyOwnReactionEvent(
  n: Note,
  update: Extract<NoteUpdate, { type: "reacted" | "unreacted" }>,
) {
  if (update.type === "reacted") {
    if (n.myReaction !== update.reaction) addReaction(n, update.reaction);
  } else if (n.myReaction === update.reaction) {
    removeReaction(n);
  }
}
function snapshotReaction(n: Note) {
  return { n, reactions: { ...n.reactions }, myReaction: n.myReaction, count: n.reactionCount };
}
function restoreReaction(s: ReturnType<typeof snapshotReaction>) {
  s.n.reactions = s.reactions;
  s.n.myReaction = s.myReaction;
  s.n.reactionCount = s.count;
}

// ---- 投票のローカル操作（1ユーザにつき: multiple=false なら1票のみ、trueなら選択肢ごとに1票） ----

function applyVote(n: Note, choice: number) {
  const c = n.poll?.choices[choice];
  if (!c) return;
  c.isVoted = true;
  c.votes += 1;
}
function snapshotPoll(n: Note) {
  return { n, choices: n.poll!.choices.map((c) => ({ ...c })) };
}
function restorePoll(s: ReturnType<typeof snapshotPoll>) {
  s.n.poll!.choices = s.choices;
}

// ---- NG 判定（Rust の filter::mute と同じ規則。表示中ノートの即時除去用） ----

function acctOf(u: Note["user"]): string {
  return u.host ? `@${u.username}@${u.host}` : `@${u.username}`;
}
function normalizeAcct(s: string): string {
  const t = s.trim().toLowerCase();
  return t.startsWith("@") ? t : `@${t}`;
}
function noteMutedOne(n: Note, cfg: MuteConfig): boolean {
  if (n.user.host) {
    const h = n.user.host.toLowerCase();
    if (cfg.ngInstances.some((i) => i.trim() && i.trim().toLowerCase() === h)) return true;
  }
  const acct = acctOf(n.user).toLowerCase();
  if (cfg.ngUsers.some((u) => u.trim() && normalizeAcct(u) === acct)) return true;
  const hay = `${n.text ?? ""} ${n.cw ?? ""}`.toLowerCase();
  return cfg.ngWords.some((w) => w.trim() && hay.includes(w.trim().toLowerCase()));
}
export function isMuted(n: Note, cfg: MuteConfig): boolean {
  return noteMutedOne(n, cfg) || (n.renote ? noteMutedOne(n.renote, cfg) : false);
}
/// 返信先(`reply` / Renote先の `reply`)が NG 設定に該当するとき、`reply` を null にしたノートを返す(Issue #486)。
/// 該当しなければ同じオブジェクトを返す。`replyId` は残すので、表示は従来の「↩ 返信」になる。
/// サーバーミュート/ワードミュートはフロントから見えないため扱わない(Rust 側が配信時に外す)。
export function stripMutedReply(n: Note, cfg: MuteConfig): Note {
  const reply = n.reply && noteMutedOne(n.reply, cfg) ? null : n.reply;
  const renote = n.renote ? stripMutedReply(n.renote, cfg) : n.renote;
  if (reply === n.reply && renote === n.renote) return n;
  return { ...n, reply, renote };
}

// ---- 通知の見出し / 音 ----

function notifTitle(type: string, actor: string): string {
  const titles: Record<string, () => string> = {
    follow: () => t("lib_notify_title_follow", { actor }),
    mention: () => t("lib_notify_title_mention", { actor }),
    reply: () => t("lib_notify_title_reply", { actor }),
    renote: () => t("lib_notify_title_renote", { actor }),
    quote: () => t("lib_notify_title_quote", { actor }),
    reaction: () => t("lib_notify_title_reaction", { actor }),
    pollEnded: () => t("lib_notify_title_poll_ended", { actor }),
    receiveFollowRequest: () => t("lib_notify_title_follow_request", { actor }),
    followRequestAccepted: () => t("lib_notify_title_follow_accepted", { actor }),
  };
  return (titles[type]?.() ?? `${actor} ${type}`).trim();
}

/// 通知音のプリセット一覧（設定UIの選択肢用）。"" は未選択＝継承を表す特別値なのでここには含めない。
export const NOTIFY_SOUND_PRESETS: { id: string; label: () => string }[] = [
  { id: "beep", label: () => t("lib_sound_beep") },
  { id: "chime", label: () => t("lib_sound_chime") },
  { id: "ping", label: () => t("lib_sound_ping") },
  { id: "pop", label: () => t("lib_sound_pop") },
];

export const app = new AppStore();

// dev の HMR で本モジュールが差し替わる際、古いインスタンスの Tauri イベント
// 購読を解除する（本番では import.meta.hot が無く、このブロックは除去される）。
if (import.meta.hot) {
  import.meta.hot.dispose(() => app.teardown());
}

export function kindLabel(kind: ColumnKind): string {
  switch (kind.type) {
    case "home":
      return "Home";
    case "local":
      return "Local";
    case "global":
      return "Global";
    case "hybrid":
      return "Hybrid";
    case "notifications":
      return t("common_notifications");
    case "list":
      return "List";
    case "search":
      return t("common_search");
    case "antenna":
      return t("common_antenna");
    case "channel":
      return t("common_channel");
    case "user":
      return "User";
    case "tag":
      return `#${kind.tag}`;
    case "tql":
      return "TQL";
  }
}
