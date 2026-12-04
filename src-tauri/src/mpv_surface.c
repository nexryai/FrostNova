// Native libmpv video surface under the webview.
//
// GTK owns the GL context: a GtkGLArea sits below the WebKitWebView in a
// GtkOverlay, and the webview draws the existing player controls with a
// transparent background. Decoded frames never cross the JavaScript bridge.
// The ambient light is rendered here for every video frame mpv delivers.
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

// The ambient light samples the frame at the size the original canvas used.
#define AMBIENT_WIDTH 64
#define AMBIENT_HEIGHT 36
#define AMBIENT_FADE_US 1000000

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
    gint64 ambient_start;
    // The frame sample, its blurred copy, and the programs that blur and show it.
    GLuint vao, fbo[2], texture[2], blur, show;
    GLint u_blur_texel, u_show_fade;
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

static GLuint shader(GLenum type, const char *version, const char *body) {
    const char *sources[] = {version, body};
    GLuint id = glCreateShader(type);
    glShaderSource(id, 2, sources, NULL);
    glCompileShader(id);
    GLint ok = 0;
    glGetShaderiv(id, GL_COMPILE_STATUS, &ok);
    if (!ok) {
        char log[512] = "";
        glGetShaderInfoLog(id, sizeof log, NULL, log);
        g_warning("FrostNova ambient shader: %s", log);
    }
    return id;
}

static const char *VERTEX =
    "out vec2 uv;\n"
    "void main() {\n"
    "    vec2 p = vec2((gl_VertexID << 1) & 2, gl_VertexID & 2);\n"
    "    uv = p;\n"
    "    gl_Position = vec4(p * 2.0 - 1.0, 0.0, 1.0);\n"
    "}\n";

// The original CSS: 120% size, blur(100px), brightness(0.6), saturate(2), opacity 0.7.
// The blur runs once on the small sample, so the window-sized pass reads one texel.
static const char *BLUR =
    "uniform sampler2D frame;\n"
    "uniform vec2 texel;\n"
    "in vec2 uv;\n"
    "out vec4 color;\n"
    "void main() {\n"
    "    vec3 sum = vec3(0.0);\n"
    "    float total = 0.0;\n"
    "    for (int x = -4; x <= 4; x++) {\n"
    "        for (int y = -4; y <= 4; y++) {\n"
    "            float w = exp(-float(x * x + y * y) / 8.0);\n"
    "            sum += texture(frame, uv + vec2(x, y) * texel).rgb * w;\n"
    "            total += w;\n"
    "        }\n"
    "    }\n"
    "    color = vec4(sum / total, 1.0);\n"
    "}\n";

static const char *SHOW =
    "uniform sampler2D frame;\n"
    "uniform float fade;\n"
    "in vec2 uv;\n"
    "out vec4 color;\n"
    "void main() {\n"
    "    vec3 c = texture(frame, (uv - 0.5) / 1.2 + 0.5).rgb * 0.6;\n"
    "    float l = dot(c, vec3(0.2126, 0.7152, 0.0722));\n"
    "    c = clamp(mix(vec3(l), c, 2.0), 0.0, 1.0);\n"
    "    color = vec4(c * 0.7 * fade, 1.0);\n"
    "}\n";

static GLuint program(const char *version, const char *fragment_body) {
    GLuint vertex = shader(GL_VERTEX_SHADER, version, VERTEX);
    GLuint fragment = shader(GL_FRAGMENT_SHADER, version, fragment_body);
    GLuint id = glCreateProgram();
    glAttachShader(id, vertex);
    glAttachShader(id, fragment);
    glLinkProgram(id);
    glDeleteShader(vertex);
    glDeleteShader(fragment);
    GLint ok = 0;
    glGetProgramiv(id, GL_LINK_STATUS, &ok);
    if (ok) {
        glUseProgram(id);
        glUniform1i(glGetUniformLocation(id, "frame"), 0);
        glUseProgram(0);
        return id;
    }
    glDeleteProgram(id);
    return 0;
}

static void ambient_free(Player *p);

static gboolean ambient_init(Player *p) {
    if (p->show) return TRUE;
    GdkGLContext *context = gtk_gl_area_get_context(GTK_GL_AREA(p->area));
    const char *version = context && gdk_gl_context_get_use_es(context)
        ? "#version 300 es\nprecision mediump float;\n"
        : "#version 150\n";
    p->blur = program(version, BLUR);
    p->show = program(version, SHOW);
    if (!p->blur || !p->show) {
        ambient_free(p);
        return FALSE;
    }
    p->u_blur_texel = glGetUniformLocation(p->blur, "texel");
    p->u_show_fade = glGetUniformLocation(p->show, "fade");
    glGenVertexArrays(1, &p->vao);
    glGenTextures(2, p->texture);
    glGenFramebuffers(2, p->fbo);
    for (int i = 0; i < 2; ++i) {
        glBindTexture(GL_TEXTURE_2D, p->texture[i]);
        glTexImage2D(GL_TEXTURE_2D, 0, GL_RGBA8, AMBIENT_WIDTH, AMBIENT_HEIGHT, 0, GL_RGBA, GL_UNSIGNED_BYTE, NULL);
        glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MIN_FILTER, GL_LINEAR);
        glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MAG_FILTER, GL_LINEAR);
        glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_WRAP_S, GL_CLAMP_TO_EDGE);
        glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_WRAP_T, GL_CLAMP_TO_EDGE);
        glBindFramebuffer(GL_FRAMEBUFFER, p->fbo[i]);
        glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_TEXTURE_2D, p->texture[i], 0);
    }
    glBindTexture(GL_TEXTURE_2D, 0);
    return TRUE;
}

static void ambient_free(Player *p) {
    if (p->blur) glDeleteProgram(p->blur);
    if (p->show) glDeleteProgram(p->show);
    if (p->vao) {
        glDeleteVertexArrays(1, &p->vao);
        glDeleteFramebuffers(2, p->fbo);
        glDeleteTextures(2, p->texture);
    }
    p->blur = p->show = p->vao = 0;
}
// Fills the area around the video with a blurred copy of the current frame.
static void ambient(Player *p, GLint target, int w, int h) {
    if (p->dw <= 0 || p->dh <= 0) return;
    // The video box in GL coordinates, whose origin is the bottom left.
    double bx = p->margin[0] * w, bw = w * (1.0 - p->margin[0] - p->margin[2]);
    double by = p->margin[3] * h, bh = h * (1.0 - p->margin[1] - p->margin[3]);
    if (bw < 2 || bh < 2) return;
    double scale = fmin(bw / p->dw, bh / p->dh);
    int vw = (int)lround(p->dw * scale), vh = (int)lround(p->dh * scale);
    int x0 = (int)lround(bx + (bw - vw) / 2), y0 = (int)lround(by + (bh - vh) / 2);
    int x1 = x0 + vw, y1 = y0 + vh;
    if (vw < 4 || vh < 4 || !ambient_init(p)) return;

    gint64 now = g_get_monotonic_time();
    if (!p->ambient_start) p->ambient_start = now;
    float fade = fminf(1.0f, (float)(now - p->ambient_start) / AMBIENT_FADE_US);

    glDisable(GL_SCISSOR_TEST);
    glDisable(GL_BLEND);
    glDisable(GL_DEPTH_TEST);
    glBindFramebuffer(GL_READ_FRAMEBUFFER, target);
    glBindFramebuffer(GL_DRAW_FRAMEBUFFER, p->fbo[0]);
    glBlitFramebuffer(x0 + 1, y0 + 1, x1 - 1, y1 - 1, 0, 0, AMBIENT_WIDTH, AMBIENT_HEIGHT, GL_COLOR_BUFFER_BIT, GL_LINEAR);
    glBindVertexArray(p->vao);
    glActiveTexture(GL_TEXTURE0);

    glBindFramebuffer(GL_FRAMEBUFFER, p->fbo[1]);
    glViewport(0, 0, AMBIENT_WIDTH, AMBIENT_HEIGHT);
    glUseProgram(p->blur);
    glUniform2f(p->u_blur_texel, 1.0f / AMBIENT_WIDTH, 1.0f / AMBIENT_HEIGHT);
    glBindTexture(GL_TEXTURE_2D, p->texture[0]);
    glDrawArrays(GL_TRIANGLES, 0, 3);

    glBindFramebuffer(GL_FRAMEBUFFER, target);
    glViewport(0, 0, w, h);
    glUseProgram(p->show);
    glUniform1f(p->u_show_fade, fade);
    glBindTexture(GL_TEXTURE_2D, p->texture[1]);
    glEnable(GL_SCISSOR_TEST);
    const int bars[4][4] = {
        {0, 0, w, y0}, {0, y1, w, h - y1}, {0, y0, x0, y1 - y0}, {x1, y0, w - x1, y1 - y0},
    };
    for (int i = 0; i < 4; ++i) {
        if (bars[i][2] <= 0 || bars[i][3] <= 0) continue;
        glScissor(bars[i][0], bars[i][1], bars[i][2], bars[i][3]);
        glDrawArrays(GL_TRIANGLES, 0, 3);
    }
    glDisable(GL_SCISSOR_TEST);
    glBindVertexArray(0);
    glBindTexture(GL_TEXTURE_2D, 0);
    glUseProgram(0);
}

// GTK uses this context to copy the area into the window and can leave pixel
// transfer state behind, which would make mpv upload frames from the wrong
// memory; mpv and the ambient pass leave their own state. Reset what either
// side assumes is at its default.
static void reset_state(int w, int h) {
    glBindBuffer(GL_PIXEL_PACK_BUFFER, 0);
    glBindBuffer(GL_PIXEL_UNPACK_BUFFER, 0);
    const GLenum store[] = {
        GL_PACK_ROW_LENGTH, GL_PACK_SKIP_ROWS, GL_PACK_SKIP_PIXELS,
        GL_UNPACK_ROW_LENGTH, GL_UNPACK_SKIP_ROWS, GL_UNPACK_SKIP_PIXELS,
        GL_UNPACK_IMAGE_HEIGHT, GL_UNPACK_SKIP_IMAGES,
    };
    for (size_t i = 0; i < G_N_ELEMENTS(store); ++i) glPixelStorei(store[i], 0);
    glPixelStorei(GL_PACK_ALIGNMENT, 4);
    glPixelStorei(GL_UNPACK_ALIGNMENT, 4);
    glActiveTexture(GL_TEXTURE0);
    glBindTexture(GL_TEXTURE_2D, 0);
    glBindVertexArray(0);
    glUseProgram(0);
    glDisable(GL_SCISSOR_TEST);
    glDisable(GL_BLEND);
    glDisable(GL_DEPTH_TEST);
    glDisable(GL_STENCIL_TEST);
    glDisable(GL_CULL_FACE);
    glColorMask(GL_TRUE, GL_TRUE, GL_TRUE, GL_TRUE);
    glViewport(0, 0, w, h);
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
    reset_state(w, h);
    mpv_render_context_render(p->render, params);
    ambient(p, target, w, h);
    glBindFramebuffer(GL_FRAMEBUFFER, target);
    reset_state(w, h);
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
    p->ambient_start = 0;
}

static void stop(Player *p) {
    release(p);
    compact(p, FALSE);
    gtk_widget_hide(p->area);
}

static void unrealize(GtkWidget *area, gpointer data) {
    Player *p = data;
    release(p);
    gtk_gl_area_make_current(GTK_GL_AREA(area));
    ambient_free(p);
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
    // Built-in Lua scripts (stats, console, track selection, ...) are not
    // needed. Older mpv versions lack some of these options, so ignore errors.
    const char *scripts[] = {
        "load-stats-overlay", "load-osd-console", "load-auto-profiles", "load-select",
        "load-positioning", "load-commands", "load-context-menu",
    };
    for (size_t i = 0; i < G_N_ELEMENTS(scripts) && result >= 0; ++i)
        mpv_set_option_string(mpv, scripts[i], "no");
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

// Records the displayed video size for the ambient light. GTK thread.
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
