import { afterEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render } from "@testing-library/svelte";
import { tick } from "svelte";
import type { DriveFile } from "../bindings/tauri.gen";
import { settleHistory } from "../test-history";

// store.svelte.ts が起動時に @tauri-apps/plugin-os の platform() を呼ぶため、
// Tauri ランタイム外(jsdom)で import が失敗しないようスタブする(NoteCard.test.ts等と同様)。
vi.mock("@tauri-apps/plugin-os", () => ({ platform: () => "linux" }));
vi.mock("@tauri-apps/plugin-opener", () => ({ openUrl: vi.fn() }));
vi.mock("@tauri-apps/plugin-notification", () => ({
  isPermissionGranted: vi.fn().mockResolvedValue(true),
  requestPermission: vi.fn().mockResolvedValue("granted"),
  sendNotification: vi.fn(),
}));
vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));
vi.mock("@tauri-apps/api/event", () => ({ listen: vi.fn().mockResolvedValue(() => {}) }));
// currentIndexが実際にどのファイルを指しているかを検証するため(画像ツールバーの
// ダウンロードボタンはcurrentのファイルURLをsaveMediaToDiskへそのまま渡す)、
// この関数呼び出し引数を間接的なcurrentIndexの観測手段として使う。
vi.mock("../lib/mediaDownload", () => ({ saveMediaToDisk: vi.fn() }));

const { default: MediaViewer } = await import("./MediaViewer.svelte");
const { saveMediaToDisk } = await import("../lib/mediaDownload");
const { app } = await import("../lib/store.svelte");

// jsdomはElement.scrollToを実装していないため、マウント時のスクロール同期(onMount)を含む
// すべてのテストで安全にレンダリングできるよう既定でno-opスタブを用意しておく。
// 挙動を検証したいテストは各itの冒頭でこの参照を上書きする。
// （その他のブラウザAPI補完は vite.config.ts の setupFiles で読み込まれる test-setup.ts にて一元管理）
Element.prototype.scrollTo = vi.fn();

function file(overrides: Partial<DriveFile>): DriveFile {
  return {
    id: "f1",
    mimeType: "image/png",
    isSensitive: false,
    url: "https://example.com/f1.png",
    thumbnailUrl: null,
    name: "f1.png",
    ...overrides,
  };
}

// history.back()/go()のpopstateは非同期なので、イベントループを少し回して待つ
const settle = settleHistory;

afterEach(async () => {
  cleanup();
  app.ui = { ...app.ui, uiMode: "auto" };
  // 履歴を戻すhistory.go()によるpopstateを次のテストに持ち越さない
  await settle();
  vi.restoreAllMocks();
});

describe("MediaViewer", () => {
  // 回帰テスト(Issue #380): スマホ版での不具合。
  // 1) <cropper-canvas>は既定でtouch-action:noneでページ全面を覆うため、ブラウザ標準の
  //    横スクロール(Scroll Snap)によるスワイプ送りが効かなかった。等倍時はpan-xにし、
  //    ズーム(cropper-imageにtranslatable)中だけnoneに戻してパンをCropper.jsに任せる。
  // 2) scrollbar-width:noneだけではWebKit/古いWebViewで横スクロールバーが出るため、
  //    ::-webkit-scrollbarも隠す。
  // 3) 前後送りボタンはhover専用表示だとタッチ端末では常に不可視になる。
  it("スマホ対応: cropper-canvasは等倍時pan-x・ズーム時noneで、スクロールバーは隠し、送りボタンはhover非対応端末で常時表示", () => {
    const { getByLabelText } = render(MediaViewer, {
      props: {
        files: [file({ id: "a", name: "a.png" }), file({ id: "b", name: "b.png" })],
        startIndex: 0,
        revealed: {},
        onclose: () => {},
      },
    });
    const canvas = document.querySelector("cropper-canvas") as HTMLElement;
    expect(canvas.classList.contains("touch-pan-x")).toBe(true);
    expect(canvas.className).toContain("has-[cropper-image[translatable]]:touch-none");
    const scroller = document.querySelector('[data-testid="media-page"]')!.parentElement as HTMLElement;
    expect(scroller.className).toContain("[&::-webkit-scrollbar]:hidden");
    expect(getByLabelText("前へ").className).toContain("[@media(hover:none)]:opacity-100");
    expect(getByLabelText("次へ").className).toContain("[@media(hover:none)]:opacity-100");
  });

  // 回帰テスト(Issue #459): 画像をパンできなかった。
  // 1) 単一ポインタのドラッグはaction="move"のハンドル上でないとACTION_MOVEにならない。
  // 2) translatableの判定がmatrix[0]>1だったため、containフィットで倍率が1未満の大きい画像は
  //    拡大してもパンが有効にならなかった。
  describe("画像のパン(Issue #459)", () => {
    function setup() {
      render(MediaViewer, {
        props: { files: [file({ id: "a", name: "a.png" })], startIndex: 0, revealed: {}, onclose: () => {} },
      });
      const canvas = document.querySelector("cropper-canvas") as HTMLElement;
      const image = document.querySelector("cropper-image") as HTMLElement;
      Object.defineProperty(canvas, "clientWidth", { value: 1200, configurable: true });
      Object.defineProperty(canvas, "clientHeight", { value: 800, configurable: true });
      const img = (image as HTMLElement & { $image: HTMLImageElement }).$image;
      Object.defineProperty(img, "naturalWidth", { value: 4000, configurable: true });
      Object.defineProperty(img, "naturalHeight", { value: 3000, configurable: true });
      return { canvas, image };
    }
    const transform = (image: HTMLElement, matrix: number[]) =>
      image.dispatchEvent(new CustomEvent("transform", { detail: { matrix } }));

    it("各画像のcropper-canvasにaction=moveのハンドルがある", () => {
      const { canvas } = setup();
      expect(canvas.querySelector('cropper-handle[action="move"]')).not.toBeNull();
    });

    it("フィット倍率(<1)のままならtranslatableを付けず、はみ出すまで拡大したら付ける", () => {
      const { image } = setup();
      transform(image, [800 / 3000, 0, 0, 800 / 3000, 0, 0]);
      expect(image.hasAttribute("translatable")).toBe(false);
      transform(image, [0.5, 0, 0, 0.5, 0, 0]);
      expect(image.hasAttribute("translatable")).toBe(true);
      transform(image, [800 / 3000, 0, 0, 800 / 3000, 0, 0]);
      expect(image.hasAttribute("translatable")).toBe(false);
    });

    it("90度回転してa=0でも、はみ出していればtranslatableが付く", () => {
      const { image } = setup();
      transform(image, [0, 1, -1, 0, 0, 0]);
      expect(image.hasAttribute("translatable")).toBe(true);
    });
  });

  // 回帰テスト(Issue #460): Cropper.jsの$rotate()は数値をラジアンとして扱うため、度数の
  // 90をそのまま渡すと90ラジアン回転になっていた。度で渡すには"90deg"のような文字列にする。
  it("回転ボタンは度単位の角度(\"90deg\"等)で$rotateを呼ぶ", async () => {
    const { getByLabelText } = render(MediaViewer, {
      props: { files: [file({ id: "a", name: "a.png" })], startIndex: 0, revealed: {}, onclose: () => {} },
    });
    const image = document.querySelector("cropper-image") as HTMLElement & { $rotate: (a: number | string) => void };
    const rotate = vi.spyOn(image, "$rotate");
    await fireEvent.click(getByLabelText("右回転"));
    expect(rotate).toHaveBeenLastCalledWith("90deg");
    await fireEvent.click(getByLabelText("左回転"));
    expect(rotate).toHaveBeenLastCalledWith("0deg");
  });

  it("Escapeキーでoncloseが呼ばれる", async () => {
    const onclose = vi.fn();
    render(MediaViewer, {
      props: {
        files: [file({ id: "a" })],
        startIndex: 0,
        revealed: {},
        onclose,
      },
    });
    await fireEvent.keyDown(window, { key: "Escape" });
    expect(onclose).toHaveBeenCalledOnce();
  });

  // 下のModalが、bodyに届いたEscapeでビューアごと閉じないための目印(Issue #698)。
  it("ルート要素にdata-escape-layerを持つ", () => {
    render(MediaViewer, {
      props: { files: [file({ id: "a" })], startIndex: 0, revealed: {}, onclose: () => {} },
    });
    expect(document.querySelector("[data-escape-layer]")).not.toBeNull();
  });

  it("背景クリックでoncloseが呼ばれる", async () => {
    const onclose = vi.fn();
    const { getByRole } = render(MediaViewer, {
      props: {
        files: [file({ id: "a" })],
        startIndex: 0,
        revealed: {},
        onclose,
      },
    });
    await fireEvent.click(getByRole("presentation"));
    expect(onclose).toHaveBeenCalledOnce();
  });

  it("ページの余白(メディア本体以外)クリックでoncloseが呼ばれる", async () => {
    const onclose = vi.fn();
    const { getByTestId } = render(MediaViewer, {
      props: { files: [file({ id: "a", mimeType: "audio/mpeg", url: "https://example.com/a.mp3" })], startIndex: 0, revealed: {}, onclose },
    });
    await fireEvent.click(getByTestId("media-page"));
    expect(onclose).toHaveBeenCalledOnce();
  });

  it("プレイヤー内のクリックではoncloseが呼ばれない", async () => {
    const onclose = vi.fn();
    const { getByTestId } = render(MediaViewer, {
      props: { files: [file({ id: "a", mimeType: "audio/mpeg", url: "https://example.com/a.mp3" })], startIndex: 0, revealed: {}, onclose },
    });
    const player = getByTestId("media-page").querySelector("media-player")!;
    await fireEvent.click(player);
    expect(onclose).not.toHaveBeenCalled();
  });

  it("押下位置から大きく動かした後のクリック(ドラッグ操作の終わり)ではoncloseが呼ばれない", async () => {
    const onclose = vi.fn();
    const { getByTestId } = render(MediaViewer, {
      props: { files: [file({ id: "a", mimeType: "audio/mpeg", url: "https://example.com/a.mp3" })], startIndex: 0, revealed: {}, onclose },
    });
    const page = getByTestId("media-page");
    await fireEvent.pointerDown(page, { clientX: 10, clientY: 10 });
    await fireEvent.click(page, { clientX: 200, clientY: 10 });
    expect(onclose).not.toHaveBeenCalled();
  });

  it("次へボタンで2件目のページへscrollToする", async () => {
    const scrollTo = vi.fn();
    Element.prototype.scrollTo = scrollTo;
    const { getByLabelText } = render(MediaViewer, {
      props: {
        files: [file({ id: "a", name: "a.png" }), file({ id: "b", name: "b.png" })],
        startIndex: 0,
        revealed: {},
        onclose: () => {},
      },
    });
    const [firstPage] = document.querySelectorAll('[data-testid="media-page"]');
    const scroller = firstPage.parentElement as HTMLDivElement;
    Object.defineProperty(scroller, "clientWidth", { configurable: true, value: 1000 });
    scrollTo.mockClear();
    await fireEvent.click(getByLabelText("次へ"));
    expect(scrollTo).toHaveBeenCalledOnce();
    expect(scrollTo.mock.instances[0]).toBe(scroller);
    expect(scrollTo).toHaveBeenCalledWith({ left: 1000, behavior: "smooth" });
  });

  // 回帰テスト: 末尾から次へ送ると先頭へラップアラウンドする。かつてはこのラップアラウンド
  // 時だけbehavior: "auto"(瞬時ジャンプ)にする特別扱いがあった(158c750)が、その仮説
  // (WebKitGTKでの長距離smoothスクロール打ち切り)は実測調査(69b28a0)で誤りと判明しており、
  // むしろこの特別扱いこそが2枚組ノート等で「前後送りが常にラップアラウンドになり、
  // 瞬時にカクッと切り替わってスムーズに見えない」というユーザー体感上の不具合の原因
  // だった。通常送りと同じくbehavior: "smooth"で統一する(goNext/goPrevのコメント参照)。
  it("末尾から次へで先頭にラップアラウンドする際もbehavior: smoothでscrollToする", async () => {
    const scrollTo = vi.fn();
    Element.prototype.scrollTo = scrollTo;
    const { getByLabelText } = render(MediaViewer, {
      props: {
        files: [
          file({ id: "a", name: "a.png" }),
          file({ id: "b", name: "b.png" }),
          file({ id: "c", name: "c.png" }),
        ],
        startIndex: 2,
        revealed: {},
        onclose: () => {},
      },
    });
    const [firstPage] = document.querySelectorAll('[data-testid="media-page"]');
    const scroller = firstPage.parentElement as HTMLDivElement;
    Object.defineProperty(scroller, "clientWidth", { configurable: true, value: 1000 });
    scrollTo.mockClear();
    await fireEvent.click(getByLabelText("次へ"));
    expect(scrollTo).toHaveBeenCalledOnce();
    expect(scrollTo.mock.instances[0]).toBe(scroller);
    expect(scrollTo).toHaveBeenCalledWith({ left: 0, behavior: "smooth" });
  });

  it("先頭から前へで末尾にラップアラウンドする際もbehavior: smoothでscrollToする", async () => {
    const scrollTo = vi.fn();
    Element.prototype.scrollTo = scrollTo;
    const { getByLabelText } = render(MediaViewer, {
      props: {
        files: [
          file({ id: "a", name: "a.png" }),
          file({ id: "b", name: "b.png" }),
          file({ id: "c", name: "c.png" }),
        ],
        startIndex: 0,
        revealed: {},
        onclose: () => {},
      },
    });
    const [firstPage] = document.querySelectorAll('[data-testid="media-page"]');
    const scroller = firstPage.parentElement as HTMLDivElement;
    Object.defineProperty(scroller, "clientWidth", { configurable: true, value: 1000 });
    scrollTo.mockClear();
    await fireEvent.click(getByLabelText("前へ"));
    expect(scrollTo).toHaveBeenCalledOnce();
    expect(scrollTo.mock.instances[0]).toBe(scroller);
    expect(scrollTo).toHaveBeenCalledWith({ left: 2000, behavior: "smooth" });
  });

  // 「B(2枚目)を開く→前後送りで他を見る→元のBに戻る」で表示位置がずれる不具合の実際の原因は
  // scrollIntoView()自体にあった(要素のgetBoundingClientRect()を見て「もう見えているか」を
  // 判定してから目的地を決める仕組みが、直前のスクロールから間もない呼び出しで古いレイアウト
  // 情報を掴んでしまいスクロールが握りつぶされる、実機WebKitGTKでのバグ)。goTo()を
  // scrollTo({left: index*clientWidth, ...})による直接計算に切り替えたことがその修正であり、
  // これは goTo() 自身のコメント参照(task-4-report.mdに実測データを記録)。
  //
  // このprogrammaticScrollActiveフラグ自体は上記の不具合の原因ではなかったが、goTo()による
  // プログラム的スクロールのアニメーションが完了しないうちに、その途中の中間scrollLeftを
  // 拾ったonScroll()の再同期(デバウンス)がcurrentIndexを誤った値に巻き戻してしまうという、
  // 別の理論的な競合を防ぐガードとして引き続き有効なため残している。ここでは「goTo()による
  // スクロールが完了する(scrollendが発火する)前に、中間的なscrollLeftから計算された誤った
  // indexでonScroll()がcurrentIndexを巻き戻してはならない」というガード自体の契約を直接
  // 検証する。scrollend発火前に正解のscrollLeftを含む後続イベントを与えてしまうとガードなしでも
  // 偶然パスしてしまうため、scrollend発火前は意図的に誤ったscrollLeftのみを与えている。
  it("goTo()によるスクロール完了前は、中間的なscrollLeftによる再同期でcurrentIndexが巻き戻らない", async () => {
    Element.prototype.scrollTo = vi.fn();
    vi.mocked(saveMediaToDisk).mockClear();

    const { getByLabelText } = render(MediaViewer, {
      props: {
        files: [
          file({ id: "a", name: "a.png", url: "https://example.com/a.png" }),
          file({ id: "b", name: "b.png", url: "https://example.com/b.png" }),
          file({ id: "c", name: "c.png", url: "https://example.com/c.png" }),
        ],
        startIndex: 0,
        revealed: {},
        onclose: () => {},
      },
    });

    const [firstPage] = document.querySelectorAll('[data-testid="media-page"]');
    const scroller = firstPage.parentElement as HTMLDivElement;
    Object.defineProperty(scroller, "clientWidth", { configurable: true, value: 1000 });

    // 次へ(A→B)をクリック。goTo()がcurrentIndexを即座に1へ進め、
    // プログラム的スクロールを開始する(programmaticScrollActive = true、
    // scrollendはまだ発火していない)。
    await fireEvent.click(getByLabelText("次へ"));

    // アニメーションがまだ目的地(index1)に到達していない、誤ったscrollLeft(index0のまま)で
    // scrollイベントが発火したと仮定する(連打・スロットリング等でこうしたタイミングのズレが
    // 起こりうる)。
    Object.defineProperty(scroller, "scrollLeft", { configurable: true, value: 0 });
    await fireEvent.scroll(scroller);

    // onScroll()の120msデバウンスを経過させる。scrollendがまだ発火していない
    // (programmaticScrollActiveがtrueのまま)ので、このscrollLeft=0(index0)から
    // 計算されたindexでcurrentIndexが巻き戻されてはならない(currentIndexはgoTo()が
    // 設定した1のまま保たれるべき)。
    await new Promise((resolve) => setTimeout(resolve, 150));

    // 画像ツールバーのダウンロードボタンはcurrentのファイルURLを渡すため、
    // currentIndexが誤って0(A)へ巻き戻っていないかをここで間接的に検証する。
    await fireEvent.click(getByLabelText("ダウンロード"));
    expect(saveMediaToDisk).toHaveBeenCalledWith("https://example.com/b.png", expect.anything(), expect.anything());
  });

  // 回帰テスト: 上のテストは「ガードが正しくかかる」ことしか検証していなかった(タスクレビュー
  // 指摘)。startIndex: 0(1枚目を開く最も一般的なケース)では、onMount()のscrollToが
  // 呼ばれてもscrollElは既にscrollLeft: 0のため実際には1pxも動かず、'scrollend'イベントは
  // 一切発火しない。これにより、programmaticScrollActiveの解除を'scrollend'の発火のみに
  // 頼っていると(かつては`if (!SCROLLEND_SUPPORTED)`でjsdom/対応ブラウザではフォールバック
  // タイマー自体をarmしていなかったため)、フラグが永久にtrueのまま残ってしまい、
  // マウント直後・最初のボタン操作前に行った最初のスワイプ操作がonScroll()の再同期に
  // 一切反映されないというリグレッションが起きていた。この回帰テストは「ガードが
  // (scrollendに頼らずフォールバックタイマー経由で)正しく解除される」ことを検証する。
  it("startIndex: 0でマウント直後(scrollendが発火しない場合)でも、フォールバックタイマー経由でcurrentIndexがスワイプに追従する", async () => {
    Element.prototype.scrollTo = vi.fn();
    vi.mocked(saveMediaToDisk).mockClear();

    const { getByLabelText } = render(MediaViewer, {
      props: {
        files: [
          file({ id: "a", name: "a.png", url: "https://example.com/a.png" }),
          file({ id: "b", name: "b.png", url: "https://example.com/b.png" }),
          file({ id: "c", name: "c.png", url: "https://example.com/c.png" }),
        ],
        startIndex: 0,
        revealed: {},
        onclose: () => {},
      },
    });

    const [firstPage] = document.querySelectorAll('[data-testid="media-page"]');
    const scroller = firstPage.parentElement as HTMLDivElement;
    Object.defineProperty(scroller, "clientWidth", { configurable: true, value: 1000 });

    // onMount()のscrollTo(startIndex: 0、既にscrollLeft: 0)は実際には何も動かさない
    // ため、scrollendイベントは発火しない。beginProgrammaticScroll()の500msフォールバック
    // タイマーだけがprogrammaticScrollActiveを解除する唯一の手段になる。
    await new Promise((resolve) => setTimeout(resolve, 550));

    // フォールバックタイマーで解除された後、ユーザーがスワイプで3枚目(index2)まで
    // 手で送ったとする(goTo()を経由しない、ネイティブスクロールのみのケース)。
    Object.defineProperty(scroller, "scrollLeft", { configurable: true, value: 2000 });
    await fireEvent.scroll(scroller);
    await new Promise((resolve) => setTimeout(resolve, 150));

    // 画像ツールバーのダウンロードボタンで、currentIndexが正しく2(C)まで
    // 追従していることを間接的に検証する。
    await fireEvent.click(getByLabelText("ダウンロード"));
    expect(saveMediaToDisk).toHaveBeenCalledWith("https://example.com/c.png", expect.anything(), expect.anything());
  });

  it("非ゼロstartIndexでマウントすると、その位置へ即座にscrollToする", () => {
    const scrollTo = vi.fn();
    Element.prototype.scrollTo = scrollTo;
    render(MediaViewer, {
      props: {
        files: [file({ id: "a", name: "a.png" }), file({ id: "b", name: "b.png" })],
        startIndex: 1,
        revealed: {},
        onclose: () => {},
      },
    });
    const [firstPage] = document.querySelectorAll('[data-testid="media-page"]');
    const scroller = firstPage.parentElement as HTMLDivElement;
    expect(scrollTo).toHaveBeenCalledOnce();
    expect(scrollTo.mock.instances[0]).toBe(scroller);
    expect(scrollTo).toHaveBeenCalledWith({ left: 1 * scroller.clientWidth, behavior: "auto" });
  });

  // 回帰テスト: cropper-imageへのbind:thisが、他の画像を見てから元の画像に戻った後も
  // 「実際に表示中の」要素を正しく指し続けるか(cropperImageElの取り違え不具合)を検証する。
  // 不具合の実態: かつてはbind:thisが単一変数cropperImageElへ`item.id === current.id`の
  // 時だけ代入するgetter/setterだったが、全アイテムの<cropper-image>要素はビューワーの
  // 生存期間中ずっとマウントされたまま(Scroll Snap構造上、破棄・再生成されない)なので、
  // あるアイテムの要素は最初にマウントされた時点(その時点でcurrentでなければ)以降
  // 二度とcropperImageElに代入されなかった。修正後はアイテムのid→要素のマップ
  // (cropperImageElsByItemId)を保持し、current.idから毎回正しく導出する。
  function setupCropperImages() {
    const cropperImages = document.querySelectorAll("cropper-image");
    expect(cropperImages).toHaveLength(2);
    const [imgA, imgB] = cropperImages as unknown as HTMLElement[];

    function stubCropperMethods(el: HTMLElement) {
      Object.assign(el, {
        $resetTransform: vi.fn(),
        $rotate: vi.fn(),
        $scale: vi.fn(),
        $zoom: vi.fn(),
      });
    }
    stubCropperMethods(imgA);
    stubCropperMethods(imgB);
    type StubbedCropperImage = HTMLElement & {
      $resetTransform: ReturnType<typeof vi.fn>;
      $rotate: ReturnType<typeof vi.fn>;
    };
    const stubbedA = imgA as StubbedCropperImage;
    const stubbedB = imgB as StubbedCropperImage;
    // マウント時のapplyImageTransform()初回呼び出しはstub設定前に発生しているため、
    // ここでは無視し、これ以降の呼び出しだけを見る。
    stubbedA.$resetTransform.mockClear();
    stubbedA.$rotate.mockClear();
    stubbedB.$resetTransform.mockClear();
    stubbedB.$rotate.mockClear();
    return { stubbedA, stubbedB };
  }

  it("単に前後送りしただけ(回転/反転していない)なら、resetTransform()は一切呼ばれない(Cropper.js自身のフィット変形を壊さない)", async () => {
    // $resetTransform()は変形行列を単位行列へ戻すだけで、Cropper.jsが画像読み込み完了時に
    // 自動適用する「コンテナに収まるようフィット+中央寄せ」の変形を再現しない。かつ、
    // その読み込み完了イベントは画像ごとに1度しか発生しないため、既に読み込み済みの
    // 画像にresetTransform()を呼んでしまうと二度とフィットが復元されない
    // (applyImageTransform()のコメント、およびtask-4-report.mdの実測記録参照)。
    // そのため、imageTransformが初期値(回転もフリップもしていない)のまま前後送りする
    // だけの、最も一般的な操作では、resetTransform()自体を一切呼んではならない。
    const { getByLabelText } = render(MediaViewer, {
      props: {
        files: [file({ id: "a", name: "a.png" }), file({ id: "b", name: "b.png" })],
        startIndex: 0,
        revealed: {},
        onclose: () => {},
      },
    });
    const { stubbedA, stubbedB } = setupCropperImages();

    await fireEvent.click(getByLabelText("次へ"));
    await fireEvent.click(getByLabelText("前へ"));

    expect(stubbedA.$resetTransform).not.toHaveBeenCalled();
    expect(stubbedB.$resetTransform).not.toHaveBeenCalled();
  });

  it("回転してから他の画像を見て戻ると、実際に表示中のcropper-image要素に対してのみ変形がリセットされる", async () => {
    const { getByLabelText } = render(MediaViewer, {
      props: {
        files: [file({ id: "a", name: "a.png" }), file({ id: "b", name: "b.png" })],
        startIndex: 0,
        revealed: {},
        onclose: () => {},
      },
    });
    const { stubbedA, stubbedB } = setupCropperImages();

    // a(1枚目)を回転する。imageTransformが初期値でなくなるため、実際に表示中の
    // a側にresetTransform()以降が適用される。
    await fireEvent.click(getByLabelText("右回転"));
    expect(stubbedA.$resetTransform).toHaveBeenCalled();
    expect(stubbedB.$resetTransform).not.toHaveBeenCalled();
    stubbedA.$resetTransform.mockClear();

    // 「次へ」でb(2枚目)へ切り替える。goTo()がimageTransformを初期値へリセットするため、
    // b自身は一度も変形されていない(pristineな)アイテムとして、resetTransform()は
    // 呼ばれない(フィット変形を壊さない)。aは既に離れているため、この時点ではまだ
    // 触れられない(回転したままDOM上に残る、これは前後送り時の仕様上の挙動)。
    await fireEvent.click(getByLabelText("次へ"));
    expect(stubbedB.$resetTransform).not.toHaveBeenCalled();
    expect(stubbedA.$resetTransform).not.toHaveBeenCalled();

    // 「前へ」で元のa(1枚目)に戻る。この時点でimageTransformは初期値だが、aは
    // 「過去に変形を適用したことがあるアイテム(dirty)」として記録されているため、
    // 実際に表示中のa側にのみresetTransform()が適用され(回転が正しく取り消される)、
    // 既に表示されていないb側へは一切呼ばれないことを確認する(取り違えバグがあれば、
    // ここでb側が呼ばれてしまう)。
    await fireEvent.click(getByLabelText("前へ"));
    expect(stubbedA.$resetTransform).toHaveBeenCalled();
    expect(stubbedB.$resetTransform).not.toHaveBeenCalled();
  });

  it("閲覧注意ファイルは未表示ならカバーを表示し、クリックで表示状態になる", async () => {
    const { getByText, queryByText } = render(MediaViewer, {
      props: {
        files: [file({ id: "a", isSensitive: true })],
        startIndex: 0,
        revealed: {},
        onclose: () => {},
      },
    });
    expect(getByText("閲覧注意（クリックで表示）")).toBeTruthy();
    await fireEvent.click(getByText("閲覧注意（クリックで表示）"));
    expect(queryByText("閲覧注意（クリックで表示）")).toBeNull();
  });

  it("音声ファイルは自前コントロールバーで表示され、panzoom用のラッパーが付かない", () => {
    render(MediaViewer, {
      props: {
        files: [file({ id: "a", mimeType: "audio/mpeg", name: "a.mp3", url: "https://example.com/a.mp3" })],
        startIndex: 0,
        revealed: {},
        onclose: () => {},
      },
    });
    expect(document.querySelector("media-controls")).toBeTruthy();
  });
});

describe("MediaViewer 低帯域幅モード", () => {
  afterEach(() => {
    app.ui = { ...app.ui, lowBandwidth: false };
  });

  it("未読み込みの添付は cropper-image を作らず、読み込み済みのものだけ作る", () => {
    app.ui = { ...app.ui, lowBandwidth: true };
    const { getByText } = render(MediaViewer, {
      props: {
        files: [file({ id: "a", name: "a.png" }), file({ id: "b", name: "b.png" })],
        startIndex: 0,
        revealed: { a: true },
        onclose: () => {},
      },
    });
    const images = document.querySelectorAll("cropper-image");
    expect(images).toHaveLength(1);
    expect(images[0].getAttribute("alt")).toBe("a.png");
    getByText("タップで読み込む");
  });

  it("開いているページのカバーをタップすると読み込む", async () => {
    app.ui = { ...app.ui, lowBandwidth: true };
    const { getByText } = render(MediaViewer, {
      props: { files: [file({ id: "a", name: "a.png" })], startIndex: 0, revealed: {}, onclose: () => {} },
    });
    expect(document.querySelector("cropper-image")).toBeNull();
    await fireEvent.click(getByText("タップで読み込む"));
    expect(document.querySelector("cropper-image")).not.toBeNull();
  });

  it("未読み込みのカバーに、ファイル名と種類・サイズを添える", () => {
    app.ui = { ...app.ui, lowBandwidth: true };
    const { getByText } = render(MediaViewer, {
      props: {
        files: [file({ id: "b", name: "b.png", size: 2048 })],
        startIndex: 0,
        revealed: {},
        onclose: () => {},
      },
    });
    getByText("タップで読み込む");
    getByText("b.png");
    getByText("画像 · 2.0 KB");
  });

  it("オフで閲覧注意のカバーには、ファイル名を添えない(従来どおり)", () => {
    app.ui = { ...app.ui, lowBandwidth: false };
    const { queryByText } = render(MediaViewer, {
      props: {
        files: [file({ id: "s", name: "s.png", size: 2048, isSensitive: true })],
        startIndex: 0,
        revealed: {},
        onclose: () => {},
      },
    });
    expect(queryByText("画像 · 2.0 KB")).toBeNull();
  });

  it("オフなら従来どおり、すべての画像を描画する", () => {
    app.ui = { ...app.ui, lowBandwidth: false };
    render(MediaViewer, {
      props: {
        files: [file({ id: "a", name: "a.png" }), file({ id: "b", name: "b.png" })],
        startIndex: 0,
        revealed: {},
        onclose: () => {},
      },
    });
    expect(document.querySelectorAll("cropper-image")).toHaveLength(2);
  });
});

describe("MediaViewer の戻る操作(Issue #778)", () => {
  const props = (onclose = vi.fn()) => ({
    files: [file({})],
    startIndex: 0,
    revealed: {},
    onclose,
  });
  const mobile = () => {
    app.ui = { ...app.ui, uiMode: "mobile" };
  };

  it("モバイルUIでは戻る操作でビューアだけが閉じ、下の画面の履歴は残る", async () => {
    mobile();
    // 下にある全画面モーダル(プロフィール画面など)
    const { pushModalHistory } = await import("../lib/modalHistory");
    const closeBelow = vi.fn();
    const releaseBelow = pushModalHistory(closeBelow);
    const onclose = vi.fn();
    render(MediaViewer, { props: props(onclose) });
    await tick();
    history.back();
    await settle();
    expect(onclose).toHaveBeenCalledTimes(1);
    expect(closeBelow).not.toHaveBeenCalled();
    releaseBelow();
  });

  it("UI側(閉じるボタン)で閉じて消えると、積んだ履歴を戻す", async () => {
    mobile();
    const go = vi.spyOn(history, "go");
    const { getByLabelText, unmount } = render(MediaViewer, { props: props() });
    await tick();
    await fireEvent.click(getByLabelText("閉じる"));
    unmount();
    await Promise.resolve();
    expect(go).toHaveBeenCalledTimes(1);
    expect(go).toHaveBeenCalledWith(-1);
  });

  it("PCでは履歴を積まない", async () => {
    app.ui = { ...app.ui, uiMode: "desktop" };
    const push = vi.spyOn(history, "pushState");
    render(MediaViewer, { props: props() });
    await tick();
    expect(push).not.toHaveBeenCalled();
  });
});
