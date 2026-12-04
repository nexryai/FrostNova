// Native libmpv video surface under the webview.
//
// GTK owns the GL context: a GtkGLArea sits below the WebKitWebView in a
// GtkOverlay, and the webview draws the existing player controls with a
// transparent background. Decoded frames never cross the JavaScript bridge.
//
// libmpv's client API may block on the thread that renders, so the GTK thread
// only creates and frees the render context and draws. Rust owns the mpv
// handle and calls the client API from worker threads.
#include <dlfcn.h>
#include <epoxy/egl.h>
#include <epoxy/gl.h>
#include <locale.h>
#include <math.h>
#include <mpv/client.h>
#include <mpv/render_gl.h>
#include <webkit2/webkit2.h>

enum { OBSERVE_WIDTH = 1, OBSERVE_HEIGHT };

typedef struct {
    GtkWidget *area;
    GtkWindow *window;
    mpv_render_context *render;
    gint dirty;
    gboolean compact;
    int old_width, old_height;
    // Margins of the video box as fractions of the window: left, top, right, bottom.
    double margin[4];
    gint64 dw, dh;
} Player;

static void *gl_proc(void *context, const char *name) {
    (void)context;
    if (eglGetCurrentContext() != EGL_NO_CONTEXT) return (void *)eglGetProcAddress(name);
    // GTK on X11 uses GLX.
    static void *(*glx)(const char *);
    if (!glx) {
        void *gl = dlopen("libGL.so.1", RTLD_LAZY | RTLD_LOCAL);
        if (gl) glx = (void *(*)(const char *))dlsym(gl, "glXGetProcAddressARB");
    }
    return glx ? glx(name) : NULL;
}

static gboolean update(gpointer data) {
    Player *p = data;
    g_atomic_int_set(&p->dirty, 0);
    if (p->render) {
        gtk_gl_area_make_current(GTK_GL_AREA(p->area));
        if (mpv_render_context_update(p->render) & MPV_RENDER_UPDATE_FRAME)
            gtk_gl_area_queue_render(GTK_GL_AREA(p->area));
    }
    return G_SOURCE_REMOVE;
}

// Called from mpv's threads; GTK must only be used on the UI thread.
//
// Redraw only when mpv has a frame, and queue it at idle priority: wry
// delivers IPC replies to the webview from idle sources, and a frame source
// that always outranks them would freeze the interface while video plays on
// a slow GPU. Sources of equal priority are dispatched together.
static void frame_ready(void *data) {
    Player *p = data;
    if (g_atomic_int_compare_and_exchange(&p->dirty, 0, 1))
        g_main_context_invoke_full(NULL, G_PRIORITY_DEFAULT_IDLE, update, p, NULL);
}

static gboolean draw(GtkGLArea *area, GdkGLContext *context, gpointer data) {
    (void)context;
    Player *p = data;
    if (!p->render) {
        glClearColor(0, 0, 0, 1);
        glClear(GL_COLOR_BUFFER_BIT);
        return TRUE;
    }
    int scale = gtk_widget_get_scale_factor(GTK_WIDGET(area));
    int w = gtk_widget_get_allocated_width(GTK_WIDGET(area)) * scale;
    int h = gtk_widget_get_allocated_height(GTK_WIDGET(area)) * scale;
    GLint target = 0;
    glGetIntegerv(GL_DRAW_FRAMEBUFFER_BINDING, &target);
    mpv_opengl_fbo fbo = {.fbo = target, .w = w, .h = h};
    int flip = 1;
    mpv_render_param params[] = {
        {MPV_RENDER_PARAM_OPENGL_FBO, &fbo}, {MPV_RENDER_PARAM_FLIP_Y, &flip}, {0},
    };
    mpv_render_context_render(p->render, params);
    return TRUE;
}

static void compact(Player *p, gboolean enable) {
    if (enable == p->compact) return;
    if (enable) {
        gtk_window_get_size(p->window, &p->old_width, &p->old_height);
        gtk_window_resize(p->window, 480, 320);
    } else {
        gtk_window_resize(p->window, p->old_width, p->old_height);
    }
    gtk_window_set_keep_above(p->window, enable);
    p->compact = enable;
}

// Frees the render context while the GL context is still usable. The mpv
// core keeps running until its owner destroys it.
static void release(Player *p) {
    if (p->render) {
        gtk_gl_area_make_current(GTK_GL_AREA(p->area));
        mpv_render_context_set_update_callback(p->render, NULL, NULL);
        mpv_render_context_free(p->render);
        p->render = NULL;
    }
    p->dw = p->dh = 0;
}

static void stop(Player *p) {
    release(p);
    compact(p, FALSE);
    gtk_widget_hide(p->area);
}

static void unrealize(GtkWidget *area, gpointer data) {
    (void)area;
    release((Player *)data);
}

static void destroy(GtkWidget *widget, gpointer data) {
    (void)widget;
    Player *p = data;
    release(p);
    // A frame update may still be queued, so the small Player struct stays
    // allocated; the window closes only when the app exits.
    g_object_unref(p->area);
}

void fn_player_attach(WebKitWebView *view) {
    GtkWidget *web = GTK_WIDGET(view);
    GtkWidget *parent = gtk_widget_get_parent(web);
    GtkWidget *overlay = gtk_overlay_new();
    Player *p = g_new0(Player, 1);
    p->window = GTK_WINDOW(gtk_widget_get_toplevel(web));
    p->area = gtk_gl_area_new();
    g_object_ref(p->area);
    gtk_gl_area_set_auto_render(GTK_GL_AREA(p->area), FALSE);
    gtk_widget_set_no_show_all(p->area, TRUE);
    gtk_container_add(GTK_CONTAINER(overlay), p->area);
    g_object_ref(web);
    gtk_container_remove(GTK_CONTAINER(parent), web);
    if (GTK_IS_BOX(parent))
        gtk_box_pack_start(GTK_BOX(parent), overlay, TRUE, TRUE, 0);
    else
        gtk_container_add(GTK_CONTAINER(parent), overlay);
    gtk_overlay_add_overlay(GTK_OVERLAY(overlay), web);
    g_object_unref(web);
    GdkRGBA transparent = {0};
    webkit_web_view_set_background_color(view, &transparent);
    gtk_widget_set_can_focus(p->area, FALSE);
    gtk_widget_show(overlay);
    gtk_widget_show(web);
    // Removing the webview from its parent dropped its keyboard focus. The
    // window may not be mapped yet, so focus it again when it is.
    gtk_widget_grab_focus(web);
    g_signal_connect_object(overlay, "map", G_CALLBACK(gtk_widget_grab_focus), web, G_CONNECT_SWAPPED);
    g_signal_connect(p->area, "render", G_CALLBACK(draw), p);
    g_signal_connect(p->area, "unrealize", G_CALLBACK(unrealize), p);
    g_object_set_data(G_OBJECT(view), "fn-player", p);
    g_signal_connect(overlay, "destroy", G_CALLBACK(destroy), p);
}

static Player *player(WebKitWebView *view) {
    return g_object_get_data(G_OBJECT(view), "fn-player");
}

static const char *MARGINS[] = {
    "video-margin-ratio-left", "video-margin-ratio-top",
    "video-margin-ratio-right", "video-margin-ratio-bottom",
};

// Starts a player for one local file and returns its mpv handle, which the
// caller owns, or NULL with an mpv error code. Runs on the GTK thread.
mpv_handle *fn_player_open(WebKitWebView *view, const char *path, int video, int *error) {
    Player *p = player(view);
    if (!p) {
        *error = MPV_ERROR_UNINITIALIZED;
        return NULL;
    }
    stop(p);
    // mpv refuses to start unless numbers use the C locale; GTK sets the user's.
    setlocale(LC_NUMERIC, "C");
    mpv_handle *mpv = mpv_create();
    if (!mpv) {
        *error = MPV_ERROR_NOMEM;
        return NULL;
    }
    // Read only the given local file: no configuration, scripts, network
    // helpers, external subtitle or audio files, or playlist references.
    const char *options[][2] = {
        {"config", "no"}, {"load-scripts", "no"}, {"ytdl", "no"},
        {"load-unsafe-playlists", "no"}, {"access-references", "no"},
        {"sub-auto", "no"}, {"audio-file-auto", "no"}, {"cover-art-auto", "no"},
        {"sid", "no"}, {"osd-level", "0"}, {"input-default-bindings", "no"},
        {"input-vo-keyboard", "no"}, {"keep-open", "yes"}, {"audio-fallback-to-null", "yes"}, {"hwdec", "auto-safe"},
        {"vo", "libmpv"}, {"vid", video ? "auto" : "no"},
    };
    int result = 0;
    for (size_t i = 0; i < G_N_ELEMENTS(options) && result >= 0; ++i)
        result = mpv_set_option_string(mpv, options[i][0], options[i][1]);
    for (int i = 0; i < 4 && result >= 0; ++i) {
        char value[G_ASCII_DTOSTR_BUF_SIZE];
        result = mpv_set_option_string(mpv, MARGINS[i], g_ascii_dtostr(value, sizeof value, p->margin[i]));
    }
    if (result >= 0) result = mpv_initialize(mpv);
    if (result >= 0) result = mpv_observe_property(mpv, OBSERVE_WIDTH, "dwidth", MPV_FORMAT_INT64);
    if (result >= 0) result = mpv_observe_property(mpv, OBSERVE_HEIGHT, "dheight", MPV_FORMAT_INT64);
    if (result >= 0 && video) {
        gtk_widget_show(p->area);
        // A file opened at startup can arrive before GTK realizes the area.
        gtk_widget_realize(p->area);
        gtk_gl_area_make_current(GTK_GL_AREA(p->area));
        GdkGLContext *context = gtk_gl_area_get_context(GTK_GL_AREA(p->area));
        if (gtk_gl_area_get_error(GTK_GL_AREA(p->area)) || !context || gdk_gl_context_get_current() != context) {
            result = MPV_ERROR_VO_INIT_FAILED;
        } else {
            mpv_opengl_init_params init = {.get_proc_address = gl_proc};
            mpv_render_param params[] = {
                {MPV_RENDER_PARAM_API_TYPE, MPV_RENDER_API_TYPE_OPENGL},
                {MPV_RENDER_PARAM_OPENGL_INIT_PARAMS, &init}, {0},
            };
            result = mpv_render_context_create(&p->render, mpv, params);
        }
        if (result >= 0) {
            mpv_render_context_set_update_callback(p->render, frame_ready, p);
        }
    }
    if (result >= 0) {
        const char *args[] = {"loadfile", path, NULL};
        result = mpv_command_async(mpv, 0, args);
    }
    if (result < 0) {
        stop(p);
        mpv_terminate_destroy(mpv);
        *error = result;
        return NULL;
    }
    return mpv;
}

// Stops rendering before the owner destroys the mpv handle. GTK thread.
void fn_player_detach(WebKitWebView *view) {
    stop(player(view));
}

// Places the video inside the box the interface reserves for it. GTK thread;
// the owner sets the matching mpv properties from a worker thread.
void fn_player_viewport(WebKitWebView *view, double left, double top, double right, double bottom) {
    Player *p = player(view);
    p->margin[0] = left;
    p->margin[1] = top;
    p->margin[2] = right;
    p->margin[3] = bottom;
    if (p->render) gtk_gl_area_queue_render(GTK_GL_AREA(p->area));
}

// Records the displayed video size. GTK thread.
void fn_player_video_size(WebKitWebView *view, gint64 width, gint64 height) {
    Player *p = player(view);
    p->dw = width;
    p->dh = height;
    if (p->render) gtk_gl_area_queue_render(GTK_GL_AREA(p->area));
}

void fn_player_compact(WebKitWebView *view, int enable) {
    compact(player(view), enable);
}

// Drains pending events of a handle. Worker thread; never the GTK thread.
void fn_player_drain(mpv_handle *mpv, int *loaded, int *error, gint64 *width, gint64 *height) {
    for (;;) {
        mpv_event *event = mpv_wait_event(mpv, 0);
        if (event->event_id == MPV_EVENT_NONE) break;
        if (event->event_id == MPV_EVENT_FILE_LOADED) *loaded = 1;
        if (event->event_id == MPV_EVENT_COMMAND_REPLY && event->error < 0) *error = event->error;
        if (event->event_id == MPV_EVENT_END_FILE) {
            mpv_event_end_file *end = event->data;
            if (end->reason == MPV_END_FILE_REASON_ERROR) *error = end->error;
        }
        if (event->event_id == MPV_EVENT_PROPERTY_CHANGE) {
            mpv_event_property *property = event->data;
            gint64 value = property->format == MPV_FORMAT_INT64 ? *(gint64 *)property->data : 0;
            if (event->reply_userdata == OBSERVE_WIDTH) *width = value;
            if (event->reply_userdata == OBSERVE_HEIGHT) *height = value;
        }
    }
}

typedef struct {
    void (*run)(void *);
    void *data;
} Call;

static gboolean call(gpointer data) {
    Call *c = data;
    c->run(c->data);
    g_free(c);
    return G_SOURCE_REMOVE;
}

// Runs a job on the GTK thread ahead of redraws. While video plays, frame
// redraws are always pending and would starve idle-priority work.
void fn_player_dispatch(void (*run)(void *), void *data) {
    Call *c = g_new(Call, 1);
    c->run = run;
    c->data = data;
    g_main_context_invoke_full(NULL, G_PRIORITY_HIGH, call, c, NULL);
}
