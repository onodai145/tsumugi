/* Linux の WebKitGTK に読み込む web extension。tauri://localhost の画面からは Referer が送られず、
 * YouTube の埋め込みがエラー 153 になるので、埋め込みページへのリクエストにだけ足す。
 * 利用者が開いた URL を残さないよう、ログは出さない。 */
#include <libsoup/soup.h>
#include <webkit2/webkit-web-extension.h>

#include "referer_match.h"

static gboolean on_send_request(WebKitWebPage *page, WebKitURIRequest *request,
                                WebKitURIResponse *redirected_response, gpointer user_data) {
    (void)page;
    (void)redirected_response;
    (void)user_data;
    SoupMessageHeaders *headers = webkit_uri_request_get_http_headers(request);
    if (headers == NULL)
        return FALSE;
    const char *referer = tsumugi_referer_for(webkit_uri_request_get_uri(request),
                                              soup_message_headers_get_one(headers, "Referer") != NULL);
    if (referer != NULL)
        soup_message_headers_replace(headers, "Referer", referer);
    return FALSE; /* リクエストは止めない */
}

static void on_page_created(WebKitWebExtension *extension, WebKitWebPage *page, gpointer user_data) {
    (void)extension;
    (void)user_data;
    g_signal_connect(page, "send-request", G_CALLBACK(on_send_request), NULL);
}

G_MODULE_EXPORT void webkit_web_extension_initialize(WebKitWebExtension *extension) {
    g_signal_connect(extension, "page-created", G_CALLBACK(on_page_created), NULL);
}
