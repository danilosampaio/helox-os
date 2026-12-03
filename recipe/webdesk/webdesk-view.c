/*
 * The window of the web desktop: one WebKit view that covers the whole screen.
 *
 * It stands in for WebKit's MiniBrowser, which Orbital centres on the screen: put full screen, it kept that
 * centred place and the page ended 128 px to the right and 28 px down. GTK's Orbital back end lets Orbital
 * choose the place of a new window and gives a later resize to Orbital only, not to the page, so the window
 * is created with the screen's size, moved to the origin once shown, and then put full screen, which removes
 * the title bar and gives the page the rows Orbital had kept for it.
 */
#include <arpa/inet.h>
#include <gtk/gtk.h>
#include <netinet/in.h>
#include <stdlib.h>
#include <string.h>
#include <sys/socket.h>
#include <unistd.h>
#include <webkit2/webkit2.h>

static const char *start_uri = "file:///usr/share/webdesk/index.html";

/*
 * The line between the page and the service bridge.
 *
 * The page could reach the bridge by itself, with a WebSocket, and does so in an ordinary browser. Here this
 * program keeps the line: two plain connections to the bridge, each used one way only, carrying lines of
 * JSON. What the page asks comes here through the engine's own channel to its embedder; what the bridge
 * says is read by a thread that only waits, and handed to the page from the main loop every few
 * milliseconds.
 *
 * Only the desktop's own page gets this. The channel is in a script world of its own, with a script that
 * runs in the top frame alone to pass the page's requests into it, so that an app's page, framed and of
 * another origin, has no way to it and still has to ask the desktop.
 */
static int requests = -1;
static GAsyncQueue *answers;
static WebKitWebView *page;

/* What is between "NAME=" and the next "&" in the part of the address after the "#". */
static char *given(const char *uri, const char *name) {
    const char *hash = strchr(uri, '#');
    char *key = g_strconcat(name, "=", NULL);
    const char *at = hash ? hash + 1 : NULL;
    char *found = NULL;
    while (at && !found) {
        if (g_str_has_prefix(at, key)) found = g_strndup(at + strlen(key), strcspn(at + strlen(key), "&"));
        at = strchr(at, '&');
        if (at) at++;
    }
    g_free(key);
    return found;
}

static int reach_bridge(const char *host, int port, const char *way, const char *token) {
    /* The bridge is started just before this program: it may be a moment from listening. */
    for (int tries = 0; tries < 50; tries++) {
        int line = socket(AF_INET, SOCK_STREAM, 0);
        struct sockaddr_in there = {.sin_family = AF_INET, .sin_port = htons(port)};
        inet_pton(AF_INET, host, &there.sin_addr);
        if (line >= 0 && connect(line, (struct sockaddr *)&there, sizeof there) == 0) {
            char *hello = g_strdup_printf("webdesk-lines %s %s\n", way, token);
            ssize_t sent = write(line, hello, strlen(hello));
            g_free(hello);
            if (sent > 0) return line;
        }
        if (line >= 0) close(line);
        g_usleep(100 * 1000);
    }
    return -1;
}

static gpointer read_answers(gpointer data) {
    int line = GPOINTER_TO_INT(data);
    GString *text = g_string_new(NULL);
    char buffer[16384];
    ssize_t count;
    while ((count = read(line, buffer, sizeof buffer)) > 0) {
        for (ssize_t i = 0; i < count; i++) {
            if (buffer[i] != '\n') {
                g_string_append_c(text, buffer[i]);
                continue;
            }
            g_async_queue_push(answers, g_string_free(text, FALSE));
            text = g_string_new(NULL);
        }
    }
    return NULL;
}

static gboolean hand_answers(gpointer data) {
    (void)data;
    char *answer;
    while ((answer = g_async_queue_try_pop(answers))) {
        /* A line of JSON is also an expression of JavaScript: it is handed over as the value it is. */
        char *script = g_strconcat("window.__webdesk&&window.__webdesk(", answer, ")", NULL);
        webkit_web_view_evaluate_javascript(page, script, -1, NULL, NULL, NULL, NULL, NULL);
        g_free(script);
        g_free(answer);
    }
    return G_SOURCE_CONTINUE;
}

static void on_asked(WebKitUserContentManager *manager, WebKitJavascriptResult *asked, gpointer data) {
    (void)manager;
    (void)data;
    char *text = jsc_value_to_string(webkit_javascript_result_get_js_value(asked));
    if (write(requests, text, strlen(text)) < 0 || write(requests, "\n", 1) < 0) g_printerr("webdesk-view: the bridge is gone\n");
    g_free(text);
}

/*
 * The pages of the web browser.
 *
 * A site cannot be shown inside the desktop's page: most refuse to be framed, and a frame would put them in
 * the desktop's own process. Each is a WebKit view of its own, laid over the desktop's page at the place the
 * desktop names: the inside of one of its windows. The desktop draws that window, its address field and
 * buttons, and tells this program what to do, a line of fields parted by tabs:
 *
 *     open ID X Y WIDTH HEIGHT ADDRESS      place ID X Y WIDTH HEIGHT      show ID 0|1
 *     go ID ADDRESS      back ID      forward ID      reload ID      stop ID      close ID
 *
 * and is told, by a call of `__webdeskSite`, the title, the address and the state of each as they change.
 * One more line, `shot 0 NAME`, asks for a picture of the whole screen, sites included, kept under that
 * name in the Pictures folder of whoever is signed in; `__webdeskShot` is told where it is.
 * Being over the page, a site hides whatever the desktop draws at the same place: the desktop shows a site
 * only while its window is the one in front and nothing of its own is open over it.
 *
 * A site gets nothing of the desktop: no line to the bridge, no script of ours, its own settings.
 */
static GtkWidget *layers;
static GHashTable *sites;

/* A text as a string of JavaScript. */
static char *quoted(const char *text) {
    GString *out = g_string_new("\"");
    for (const unsigned char *at = (const unsigned char *)(text ? text : ""); *at; at++) {
        if (*at == '"' || *at == '\\') g_string_append_printf(out, "\\%c", *at);
        else if (*at < 0x20 || *at == '<') g_string_append_printf(out, "\\u%04x", *at);
        else g_string_append_c(out, (char)*at);
    }
    g_string_append_c(out, '"');
    return g_string_free(out, FALSE);
}

static void tell_of_site(WebKitWebView *site) {
    char *title = quoted(webkit_web_view_get_title(site));
    char *uri = quoted(webkit_web_view_get_uri(site));
    char *script = g_strdup_printf("window.__webdeskSite&&window.__webdeskSite({id:%d,title:%s,url:%s,loading:%s,back:%s,forward:%s})",
                                   GPOINTER_TO_INT(g_object_get_data(G_OBJECT(site), "webdesk-id")), title, uri,
                                   webkit_web_view_is_loading(site) ? "true" : "false", webkit_web_view_can_go_back(site) ? "true" : "false",
                                   webkit_web_view_can_go_forward(site) ? "true" : "false");
    webkit_web_view_evaluate_javascript(page, script, -1, NULL, NULL, NULL, NULL, NULL);
    g_free(script);
    g_free(uri);
    g_free(title);
}

static void on_site_changed(GObject *site, GParamSpec *what, gpointer data) {
    (void)what;
    (void)data;
    tell_of_site(WEBKIT_WEB_VIEW(site));
}

static void on_site_history(WebKitBackForwardList *list, WebKitBackForwardListItem *added, gpointer removed, gpointer site) {
    (void)list;
    (void)added;
    (void)removed;
    tell_of_site(WEBKIT_WEB_VIEW(site));
}

/* A link that asks for a window of its own opens where it was clicked: there are no other windows. */
static GtkWidget *on_site_wants_window(WebKitWebView *site, WebKitNavigationAction *action, gpointer data) {
    (void)data;
    webkit_web_view_load_request(site, webkit_navigation_action_get_request(action));
    return NULL;
}

/* A download would need somewhere to be put and someone to ask: not yet. Everything else goes ahead. */
static gboolean on_site_decides(WebKitWebView *site, WebKitPolicyDecision *decision, WebKitPolicyDecisionType type, gpointer data) {
    (void)site;
    (void)data;
    if (type != WEBKIT_POLICY_DECISION_TYPE_RESPONSE || webkit_response_policy_decision_is_mime_type_supported(WEBKIT_RESPONSE_POLICY_DECISION(decision))) return FALSE;
    webkit_policy_decision_ignore(decision);
    return TRUE;
}

/* The desktop's key combinations are the desktop's to answer while the keyboard is in a site too: they are
   handed to its page, which knows them by these names (shell/src/shortcuts.ts), and the site never sees them. */
static gboolean on_site_key(GtkWidget *site, GdkEventKey *event, gpointer data) {
    (void)site;
    (void)data;
    guint held = event->state & (GDK_CONTROL_MASK | GDK_MOD1_MASK);
    guint key = gdk_keyval_to_lower(event->keyval);
    const char *shortcut = NULL;
    if (held == GDK_MOD1_MASK) shortcut = key == GDK_KEY_Tab ? "switch" : key == GDK_KEY_F4 ? "close" : key == GDK_KEY_space ? "launcher" : NULL;
    if (held == (GDK_CONTROL_MASK | GDK_MOD1_MASK)) shortcut = key == GDK_KEY_t ? "terminal" : key == GDK_KEY_l ? "lock" : key == GDK_KEY_s ? "shot" : NULL;
    if (key == GDK_KEY_Print) shortcut = "shot";
    if (!shortcut) return FALSE;
    char *script = g_strdup_printf("window.__webdeskKey&&window.__webdeskKey('%s')", shortcut);
    webkit_web_view_evaluate_javascript(page, script, -1, NULL, NULL, NULL, NULL, NULL);
    g_free(script);
    return TRUE;
}

/* A name that could not be looked up is asked for again, twice at most: on Redox about one lookup in eight
   fails for no reason that lasts, and the page it was for would otherwise be an error to reload by hand. */
static gboolean on_site_failed(WebKitWebView *site, WebKitLoadEvent event, const char *uri, GError *error, gpointer data) {
    (void)event;
    (void)data;
    int tries = GPOINTER_TO_INT(g_object_get_data(G_OBJECT(site), "webdesk-tries"));
    gboolean lookup = error->domain == G_RESOLVER_ERROR || g_str_has_prefix(error->message, "Error resolving");
    if (!lookup || tries >= 2) return FALSE;
    g_object_set_data(G_OBJECT(site), "webdesk-tries", GINT_TO_POINTER(tries + 1));
    webkit_web_view_load_uri(site, uri);
    return TRUE;
}

static void on_site_loaded(WebKitWebView *site, WebKitLoadEvent event, gpointer data) {
    (void)data;
    if (event == WEBKIT_LOAD_FINISHED) g_object_set_data(G_OBJECT(site), "webdesk-tries", NULL);
}

/* Draws everything this window shows, the desktop and the sites over it, into a picture file. */
static void take_shot(const char *name) {
    char *folder = g_build_filename(g_get_home_dir(), "Pictures", NULL);
    /* The name is one step of a path, whatever the page sent. */
    char *file = g_path_get_basename(name);
    char *path = g_build_filename(folder, file, NULL);
    int width = gtk_widget_get_allocated_width(layers), height = gtk_widget_get_allocated_height(layers);
    cairo_surface_t *picture = cairo_image_surface_create(CAIRO_FORMAT_RGB24, width, height);
    cairo_t *pen = cairo_create(picture);
    gtk_widget_draw(layers, pen);
    cairo_destroy(pen);
    gboolean kept = g_mkdir_with_parents(folder, 0755) == 0 && cairo_surface_write_to_png(picture, path) == CAIRO_STATUS_SUCCESS;
    cairo_surface_destroy(picture);

    char *said = quoted(path);
    char *script = kept ? g_strdup_printf("window.__webdeskShot&&window.__webdeskShot({path:%s})", said) : g_strdup("window.__webdeskShot&&window.__webdeskShot({})");
    webkit_web_view_evaluate_javascript(page, script, -1, NULL, NULL, NULL, NULL, NULL);
    g_free(script);
    g_free(said);
    g_free(path);
    g_free(file);
    g_free(folder);
}

/* No hints in windows of their own: what a page says when the pointer rests on something (its `title`)
   GTK would show in a window apart, which on Orbital comes with a title bar and takes the keyboard. */
static gboolean on_hint(GtkWidget *view, int x, int y, gboolean by_keyboard, GtkTooltip *hint, gpointer data) {
    (void)x;
    (void)y;
    (void)by_keyboard;
    (void)hint;
    (void)data;
    g_signal_stop_emission_by_name(view, "query-tooltip");
    return FALSE;
}

static void place_site(GtkWidget *site, char **at) {
    gtk_widget_set_margin_start(site, atoi(at[0]));
    gtk_widget_set_margin_top(site, atoi(at[1]));
    gtk_widget_set_size_request(site, MAX(atoi(at[2]), 1), MAX(atoi(at[3]), 1));
}

static gboolean on_context_menu(WebKitWebView *view, WebKitContextMenu *menu, GdkEvent *event, WebKitHitTestResult *hit, gpointer data);

static void on_site_asked(WebKitUserContentManager *manager, WebKitJavascriptResult *asked, gpointer data) {
    (void)manager;
    (void)data;
    char *text = jsc_value_to_string(webkit_javascript_result_get_js_value(asked));
    char **said = g_strsplit(text, "\t", 7);
    guint count = g_strv_length(said);
    int id = count > 1 ? atoi(said[1]) : 0;
    GtkWidget *site = id ? g_hash_table_lookup(sites, GINT_TO_POINTER(id)) : NULL;
    const char *deed = count ? said[0] : "";

    if (g_str_equal(deed, "open") && count == 7 && id && !site) {
        site = webkit_web_view_new();
        g_object_set_data(G_OBJECT(site), "webdesk-id", GINT_TO_POINTER(id));
        gtk_widget_set_halign(site, GTK_ALIGN_START);
        gtk_widget_set_valign(site, GTK_ALIGN_START);
        place_site(site, said + 2);
        g_signal_connect(site, "notify::title", G_CALLBACK(on_site_changed), NULL);
        g_signal_connect(site, "notify::uri", G_CALLBACK(on_site_changed), NULL);
        g_signal_connect(site, "notify::is-loading", G_CALLBACK(on_site_changed), NULL);
        g_signal_connect(webkit_web_view_get_back_forward_list(WEBKIT_WEB_VIEW(site)), "changed", G_CALLBACK(on_site_history), site);
        g_signal_connect(site, "create", G_CALLBACK(on_site_wants_window), NULL);
        g_signal_connect(site, "decide-policy", G_CALLBACK(on_site_decides), NULL);
        g_signal_connect(site, "key-press-event", G_CALLBACK(on_site_key), NULL);
        g_signal_connect(site, "query-tooltip", G_CALLBACK(on_hint), NULL);
        g_signal_connect(site, "load-failed", G_CALLBACK(on_site_failed), NULL);
        g_signal_connect(site, "load-changed", G_CALLBACK(on_site_loaded), NULL);
        /* The engine's own menu would be a window of its own, which on Orbital takes the keyboard away. */
        g_signal_connect(site, "context-menu", G_CALLBACK(on_context_menu), NULL);
        g_hash_table_insert(sites, GINT_TO_POINTER(id), site);
        gtk_overlay_add_overlay(GTK_OVERLAY(layers), site);
        gtk_widget_show(site);
        webkit_web_view_load_uri(WEBKIT_WEB_VIEW(site), said[6]);
    } else if (g_str_equal(deed, "shot") && count == 3) {
        take_shot(said[2]);
    } else if (!site) {
        /* Nothing to act on: a site already closed, or a line that says nothing known. */
    } else if (g_str_equal(deed, "place") && count == 6) {
        place_site(site, said + 2);
    } else if (g_str_equal(deed, "show") && count == 3) {
        gtk_widget_set_visible(site, atoi(said[2]) != 0);
        /* The keyboard goes back to the desktop when the site it was in is put out of sight. */
        if (!atoi(said[2])) gtk_widget_grab_focus(GTK_WIDGET(page));
    } else if (g_str_equal(deed, "go") && count == 3) {
        webkit_web_view_load_uri(WEBKIT_WEB_VIEW(site), said[2]);
    } else if (g_str_equal(deed, "back")) {
        webkit_web_view_go_back(WEBKIT_WEB_VIEW(site));
    } else if (g_str_equal(deed, "forward")) {
        webkit_web_view_go_forward(WEBKIT_WEB_VIEW(site));
    } else if (g_str_equal(deed, "reload")) {
        webkit_web_view_reload(WEBKIT_WEB_VIEW(site));
    } else if (g_str_equal(deed, "stop")) {
        webkit_web_view_stop_loading(WEBKIT_WEB_VIEW(site));
    } else if (g_str_equal(deed, "close")) {
        g_hash_table_remove(sites, GINT_TO_POINTER(id));
        gtk_widget_destroy(site);
        gtk_widget_grab_focus(GTK_WIDGET(page));
    }
    g_strfreev(said);
    g_free(text);
}

/* Lets the desktop's page, and no other, ask for sites: the same way its requests to the bridge travel. */
static void serve_sites(WebKitUserContentManager *content) {
    sites = g_hash_table_new(g_direct_hash, g_direct_equal);
    g_signal_connect(content, "script-message-received::sites", G_CALLBACK(on_site_asked), NULL);
    webkit_user_content_manager_register_script_message_handler_in_world(content, "sites", "webdesk");
    WebKitUserScript *relay = webkit_user_script_new_for_world(
        "document.documentElement.dataset.webdeskSites = 'window';"
        "addEventListener('webdesk-site', () => {"
        "  const root = document.documentElement;"
        "  const asked = root.getAttribute('data-webdesk-site');"
        "  root.removeAttribute('data-webdesk-site');"
        "  if (asked !== null) webkit.messageHandlers.sites.postMessage(asked);"
        "});",
        WEBKIT_USER_CONTENT_INJECT_TOP_FRAME, WEBKIT_USER_SCRIPT_INJECT_AT_DOCUMENT_START, "webdesk", NULL, NULL);
    webkit_user_content_manager_add_script(content, relay);
    webkit_user_script_unref(relay);
}

/* Opens the line, if the address names a token to present to the bridge. Without it, or without a bridge
   answering, the page is left to reach the bridge by itself. */
static WebKitUserContentManager *line_to_bridge(const char *uri) {
    WebKitUserContentManager *content = webkit_user_content_manager_new();
    char *token = given(uri, "token");
    if (!token) return content;

    char *bridge = given(uri, "bridge"); /* ws://HOST:PORT, when it is not the usual one */
    const char *where = bridge && g_str_has_prefix(bridge, "ws://") ? bridge + 5 : "127.0.0.1:7878";
    char *host = g_strndup(where, strcspn(where, ":"));
    int port = strchr(where, ':') ? atoi(strchr(where, ':') + 1) : 7878;

    int down = reach_bridge(host, port, "down", token);
    requests = down >= 0 ? reach_bridge(host, port, "up", token) : -1;
    if (requests >= 0) {
        answers = g_async_queue_new();
        g_thread_new("bridge", read_answers, GINT_TO_POINTER(down));
        g_timeout_add(5, hand_answers, NULL);
        g_signal_connect(content, "script-message-received::bridge", G_CALLBACK(on_asked), NULL);
        webkit_user_content_manager_register_script_message_handler_in_world(content, "bridge", "webdesk");
        WebKitUserScript *relay = webkit_user_script_new_for_world(
            /* The request is left in an attribute of the document, which both worlds see: what an event
               carries with it does not cross from the page's world to this one. */
            "const root = document.documentElement;"
            "root.dataset.webdeskBridge = 'window';"
            "addEventListener('webdesk-ask', () => {"
            "  const asked = root.getAttribute('data-webdesk-ask');"
            "  root.removeAttribute('data-webdesk-ask');"
            "  if (asked !== null) webkit.messageHandlers.bridge.postMessage(asked);"
            "});",
            WEBKIT_USER_CONTENT_INJECT_TOP_FRAME, WEBKIT_USER_SCRIPT_INJECT_AT_DOCUMENT_START, "webdesk", NULL, NULL);
        webkit_user_content_manager_add_script(content, relay);
        webkit_user_script_unref(relay);
    } else {
        g_printerr("webdesk-view: no line to the bridge at %s; the page will try by itself\n", where);
    }
    g_free(host);
    g_free(bridge);
    g_free(token);
    return content;
}

static gboolean cover_screen(gpointer data) {
    GtkWindow *window = GTK_WINDOW(data);

    gtk_window_move(window, 0, 0);
    gtk_window_fullscreen(window);
    return G_SOURCE_REMOVE;
}

/* The desktop is the only thing on screen: if its process dies, it is loaded again, and the sites it had
   open, which the new page knows nothing of, are closed. */
static void on_web_process_terminated(WebKitWebView *view, WebKitWebProcessTerminationReason reason, gpointer data) {
    (void)reason;
    (void)data;
    GList *open = g_hash_table_get_values(sites);
    g_list_foreach(open, (GFunc)(void (*)(void))gtk_widget_destroy, NULL);
    g_list_free(open);
    g_hash_table_remove_all(sites);
    webkit_web_view_load_uri(view, start_uri);
}

/* No browser menu (back, reload, inspect) over the desktop. */
static gboolean on_context_menu(WebKitWebView *view, WebKitContextMenu *menu, GdkEvent *event, WebKitHitTestResult *hit, gpointer data) {
    (void)view;
    (void)menu;
    (void)event;
    (void)hit;
    (void)data;
    return TRUE;
}

int main(int argc, char **argv) {
    gtk_init(&argc, &argv);
    if (argc > 1) start_uri = argv[1];

    /* GTK keeps what is copied in a window of its own that nobody sees, made the first time anything is
       copied or selected, and the first accent typed counts: Orbital gives the keyboard to every new
       window, so the desktop lost it there and then, until a click. Made now, before the desktop's window,
       it is the desktop's window that comes last and has the keyboard. */
    gtk_clipboard_set_text(gtk_clipboard_get(GDK_SELECTION_PRIMARY), "", 0);

    GtkWidget *window = gtk_window_new(GTK_WINDOW_TOPLEVEL);
    gtk_window_set_title(GTK_WINDOW(window), "Web desktop");
    GdkMonitor *monitor = gdk_display_get_monitor(gdk_display_get_default(), 0);
    GdkRectangle screen;
    gdk_monitor_get_geometry(monitor, &screen);
    gtk_window_set_default_size(GTK_WINDOW(window), screen.width, screen.height);
    g_signal_connect(window, "destroy", G_CALLBACK(gtk_main_quit), NULL);

    /* Until the page has painted, the window shows what is behind it (the picture webdesk-splash keeps at
       the back) where the screen allows see-through windows, and the page's dark ground where it does
       not: left to itself it is white for a second or more. */
    GdkVisual *see_through = gdk_screen_get_rgba_visual(gdk_screen_get_default());
    if (see_through) gtk_widget_set_visual(window, see_through);
    GtkCssProvider *ground_style = gtk_css_provider_new();
    gtk_css_provider_load_from_data(ground_style, see_through ? "window { background-color: transparent; }" : "window { background-color: #01060b; }", -1, NULL);
    gtk_style_context_add_provider_for_screen(gdk_screen_get_default(), GTK_STYLE_PROVIDER(ground_style), GTK_STYLE_PROVIDER_PRIORITY_APPLICATION);
    const GdkRGBA ground = {1 / 255.0, 6 / 255.0, 11 / 255.0, see_through ? 0.0 : 1.0};

    WebKitUserContentManager *content = line_to_bridge(start_uri);
    /* Sites are for the desktop of someone signed in, which is the page that has a line to the bridge. */
    serve_sites(content);
    GtkWidget *view = webkit_web_view_new_with_user_content_manager(content);
    page = WEBKIT_WEB_VIEW(view);
    webkit_web_view_set_background_color(WEBKIT_WEB_VIEW(view), &ground);
    /* The desktop's own pages may read what was copied when asked to paste (the Terminal's Ctrl+Shift+V):
       there is nothing here but those pages. */
    webkit_settings_set_javascript_can_access_clipboard(webkit_web_view_get_settings(WEBKIT_WEB_VIEW(view)), TRUE);
    g_signal_connect(view, "web-process-terminated", G_CALLBACK(on_web_process_terminated), NULL);
    g_signal_connect(view, "context-menu", G_CALLBACK(on_context_menu), NULL);
    g_signal_connect(view, "query-tooltip", G_CALLBACK(on_hint), NULL);
    layers = gtk_overlay_new();
    gtk_container_add(GTK_CONTAINER(layers), view);
    gtk_container_add(GTK_CONTAINER(window), layers);
    webkit_web_view_load_uri(WEBKIT_WEB_VIEW(view), start_uri);

    gtk_widget_show_all(window);
    /* Once now and once after Orbital has had time to place and announce the window. */
    g_idle_add(cover_screen, window);
    g_timeout_add(500, cover_screen, window);
    gtk_main();
    return 0;
}
