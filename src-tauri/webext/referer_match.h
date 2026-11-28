/* YouTube の埋め込みへのリクエストに足す Referer の判定(設計は
 * docs/superpowers/specs/2026-11-28-youtube-embed-referer-design.md)。 */
#pragma once
#include <stdbool.h>

/* アプリの ID(tauri.conf.json の identifier)をホストにした URL。YouTube が指定する形。 */
#define TSUMUGI_REFERER "https://com.onodai.tsumugi"

/* url へのリクエストに足す Referer。足さない場合は NULL。 */
const char *tsumugi_referer_for(const char *url, bool has_referer);
