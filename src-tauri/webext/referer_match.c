#include "referer_match.h"
#include <stddef.h>
#include <string.h>

const char *tsumugi_referer_for(const char *url, bool has_referer) {
    static const char *const prefixes[] = {
        "https://www.youtube.com/embed/",
        "https://www.youtube-nocookie.com/embed/",
    };
    if (url == NULL || has_referer)
        return NULL;
    for (size_t i = 0; i < sizeof prefixes / sizeof *prefixes; i++) {
        if (strncmp(url, prefixes[i], strlen(prefixes[i])) == 0)
            return TSUMUGI_REFERER;
    }
    return NULL;
}
