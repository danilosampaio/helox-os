// libpulse.so.0 for Helox: the part of PulseAudio's client library that Firefox's sound backend
// (cubeb-pulse-rs, which looks the library up by that name when it starts) asks for, played through
// Redox's mixer, /scheme/audio (44100 Hz, stereo, 16 bits). There is no PulseAudio here: one "server",
// one output ("helox"), no inputs. Every function the backend looks up must exist, or it gives up on
// the whole library; those it has no use for here do nothing.
//
// One thread (the "main loop" the backend starts) does all the work, as PulseAudio's does: it answers
// the questions asked of the server, asks each playing stream for sound when there is room for it, and
// feeds the mixer. The mixer takes sound without waiting when it has room for it and refuses it when it
// has not, so the thread tries again a few milliseconds later. Where a sound is in time (which Firefox
// keeps the picture of a video by) is what was given to the mixer less what the mixer still holds, and
// that is reckoned by the clock. Without a mixer (no sound card), sound is taken at the pace it would be
// played and thrown away, so that a video still runs at its speed.
//
// HELOX_PULSE_LOG in the environment makes it say what it does: on standard error, or, if it is a path
// (it starts with a slash), at the end of that file.
#define _GNU_SOURCE
#include <errno.h>
#include <fcntl.h>
#include <pthread.h>
#include <stdarg.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/time.h>
#include <time.h>
#include <unistd.h>

// ---- what PulseAudio's headers would have said (the layouts are part of its interface)
typedef uint64_t pa_usec_t;
typedef uint32_t pa_volume_t;
typedef struct { int format; uint32_t rate; uint8_t channels; } pa_sample_spec;
typedef struct { uint8_t channels; int map[32]; } pa_channel_map;
typedef struct { uint8_t channels; pa_volume_t values[32]; } pa_cvolume;
typedef struct { uint32_t maxlength, tlength, prebuf, minreq, fragsize; } pa_buffer_attr;
typedef struct {
    const char *user_name, *host_name, *server_version, *server_name;
    pa_sample_spec sample_spec;
    const char *default_sink_name, *default_source_name;
    uint32_t cookie;
    pa_channel_map channel_map;
} pa_server_info;
typedef struct {
    const char *name; uint32_t index; const char *description;
    pa_sample_spec sample_spec; pa_channel_map channel_map; uint32_t owner_module;
    pa_cvolume volume; int mute; uint32_t monitor_source; const char *monitor_source_name;
    pa_usec_t latency; const char *driver; unsigned flags; void *proplist;
    pa_usec_t configured_latency; pa_volume_t base_volume; int state; uint32_t n_volume_steps;
    uint32_t card; uint32_t n_ports; void **ports; void *active_port; uint8_t n_formats; void **formats;
} pa_sink_info;

enum { PA_SAMPLE_U8 = 0, PA_SAMPLE_S16LE = 3, PA_SAMPLE_FLOAT32LE = 5 };
enum { PA_CONTEXT_UNCONNECTED, PA_CONTEXT_CONNECTING, PA_CONTEXT_AUTHORIZING, PA_CONTEXT_SETTING_NAME, PA_CONTEXT_READY, PA_CONTEXT_FAILED, PA_CONTEXT_TERMINATED };
enum { PA_STREAM_UNCONNECTED, PA_STREAM_CREATING, PA_STREAM_READY, PA_STREAM_FAILED, PA_STREAM_TERMINATED };
enum { PA_OPERATION_RUNNING, PA_OPERATION_DONE, PA_OPERATION_CANCELLED };
enum { PA_OK = 0, PA_ERR_INVALID = 3, PA_ERR_NOTSUPPORTED = 19 };
#define PA_SINK_HARDWARE 0x004u
#define PA_SINK_FLAT_VOLUME 0x040u
#define PA_VOLUME_NORM 0x10000u
#define PA_CHANNEL_POSITION_MONO 0
#define PA_CHANNEL_POSITION_FRONT_LEFT 1
#define PA_CHANNEL_POSITION_FRONT_RIGHT 2

typedef struct pa_mainloop_api pa_mainloop_api;
typedef struct pa_threaded_mainloop pa_threaded_mainloop;
typedef struct pa_context pa_context;
typedef struct pa_stream pa_stream;
typedef struct pa_operation pa_operation;
typedef struct pa_time_event pa_time_event;

typedef void (*pa_time_event_cb_t)(pa_mainloop_api *, pa_time_event *, const struct timeval *, void *);
typedef void (*pa_once_cb_t)(pa_mainloop_api *, void *);
typedef void (*pa_context_notify_cb_t)(pa_context *, void *);
typedef void (*pa_context_success_cb_t)(pa_context *, int, void *);
typedef void (*pa_context_subscribe_cb_t)(pa_context *, int, uint32_t, void *);
typedef void (*pa_server_info_cb_t)(pa_context *, const pa_server_info *, void *);
typedef void (*pa_info_list_cb_t)(pa_context *, const void *, int, void *);
typedef void (*pa_stream_notify_cb_t)(pa_stream *, void *);
typedef void (*pa_stream_request_cb_t)(pa_stream *, size_t, void *);
typedef void (*pa_stream_success_cb_t)(pa_stream *, int, void *);
typedef void (*pa_operation_notify_cb_t)(pa_operation *, void *);
typedef void (*pa_free_cb_t)(void *);

struct pa_mainloop_api {
    void *userdata;
    void *io_new, *io_enable, *io_free, *io_set_destroy;
    void *time_new, *time_restart;
    void (*time_free)(pa_time_event *);
    void *time_set_destroy;
    void *defer_new, *defer_enable, *defer_free, *defer_set_destroy;
    void *quit;
};

// ---- ours
#define MIXER_RATE 44100
#define MIXER_HOLDS 2048 // frames the mixer keeps for one program before it refuses more
#define PIECE 512        // frames handed to the mixer at a time

enum job_kind { JOB_ONCE, JOB_CONTEXT_STATE, JOB_SERVER_INFO, JOB_SINK_INFO, JOB_NO_INFO, JOB_CONTEXT_SUCCESS, JOB_STREAM_STATE, JOB_STREAM_SUCCESS, JOB_CORK };

struct job {
    struct job *next;
    enum job_kind kind;
    void (*cb)(void);
    void *userdata;
    pa_context *context;
    pa_stream *stream;
    pa_operation *operation;
    int value;
};

struct pa_operation { int refs, state; };

struct pa_time_event {
    pa_time_event *next;
    pa_threaded_mainloop *loop;
    pa_usec_t when;
    pa_time_event_cb_t cb;
    void *userdata;
    int dead, running;
};

struct pa_threaded_mainloop {
    pa_mainloop_api api;
    pthread_mutex_t mutex;
    pthread_cond_t told, work; // told: pa_threaded_mainloop_signal; work: something for the thread to do
    pthread_t thread, owner;
    int depth, started, stop;
    struct job *first, *last;
    pa_time_event *timers;
    pa_stream *streams;
};

struct pa_context {
    int refs, state;
    pa_threaded_mainloop *loop;
    pa_context_notify_cb_t state_cb;
    void *state_userdata;
};

struct pa_stream {
    int refs, state, corked, playback;
    pa_stream *next; // in the loop's list while connected
    pa_context *context;
    pa_sample_spec spec;
    pa_channel_map map;
    pa_buffer_attr attr;
    pa_stream_notify_cb_t state_cb; void *state_userdata;
    pa_stream_request_cb_t write_cb; void *write_userdata;
    uint8_t *held; size_t held_bytes, held_room; // sound taken from the program, not yet given to the mixer
    void *lent; size_t lent_room;                // the buffer of pa_stream_begin_write
    int mixer;                                   // the mixer's descriptor, or -1: no mixer
    double step_at;                              // where in `held` the next frame for the mixer is taken (resampling)
    uint64_t given;                              // frames of the program's sound that went to the mixer
    double in_mixer; pa_usec_t reckoned;         // frames the mixer still holds, as of `reckoned`
    pa_usec_t refused_since;                     // the mixer has refused sound since then (0: it has not)
    pa_usec_t last_time;                         // what pa_stream_get_time last said: it never goes back
};

// Each message is one write, so that it stays whole among what other threads and processes say.
static int talks = -2; // the descriptor to say things to; -1: nowhere; -2: not looked up yet
static void say(const char *format, ...) {
    if (talks == -2) {
        const char *where = getenv("HELOX_PULSE_LOG");
        talks = !where ? -1 : where[0] == '/' ? open(where, O_WRONLY | O_CREAT | O_APPEND | O_CLOEXEC, 0666) : 2;
    }
    if (talks < 0) return;
    char line[400];
    int at = snprintf(line, sizeof line, "libpulse-helox[%d]: ", (int)getpid());
    va_list list; va_start(list, format);
    at += vsnprintf(line + at, sizeof line - (size_t)at - 1, format, list);
    va_end(list);
    if (at > (int)sizeof line - 2) at = (int)sizeof line - 2;
    line[at++] = '\n';
    if (write(talks, line, (size_t)at) < 0) talks = -1;
}

pa_usec_t pa_rtclock_now(void) {
    struct timespec now; clock_gettime(CLOCK_MONOTONIC, &now);
    return (pa_usec_t)now.tv_sec * 1000000u + (pa_usec_t)now.tv_nsec / 1000u;
}

// ---- the lock (may be taken again by the thread that holds it, as PulseAudio's) and the loop
static int mine(pa_threaded_mainloop *m) { return m->depth > 0 && pthread_equal(m->owner, pthread_self()); }
void pa_threaded_mainloop_lock(pa_threaded_mainloop *m) {
    if (mine(m)) { m->depth++; return; }
    pthread_mutex_lock(&m->mutex); m->owner = pthread_self(); m->depth = 1;
}
void pa_threaded_mainloop_unlock(pa_threaded_mainloop *m) {
    if (!mine(m)) return;
    if (--m->depth == 0) pthread_mutex_unlock(&m->mutex);
}
void pa_threaded_mainloop_wait(pa_threaded_mainloop *m) {
    if (!mine(m)) return;
    int depth = m->depth; m->depth = 0;
    pthread_cond_wait(&m->told, &m->mutex);
    m->owner = pthread_self(); m->depth = depth;
}
void pa_threaded_mainloop_signal(pa_threaded_mainloop *m, int wait_for_accept) { (void)wait_for_accept; pthread_cond_broadcast(&m->told); }
int pa_threaded_mainloop_in_thread(pa_threaded_mainloop *m) { return m->started && pthread_equal(m->thread, pthread_self()); }
pa_mainloop_api *pa_threaded_mainloop_get_api(pa_threaded_mainloop *m) { return &m->api; }

static void time_free(pa_time_event *e) {
    // Called with the lock held, also from inside the event's own callback.
    pa_threaded_mainloop *m = e->loop;
    if (e->running) { e->dead = 1; return; }
    for (pa_time_event **at = &m->timers; *at; at = &(*at)->next) if (*at == e) { *at = e->next; break; }
    free(e);
}

pa_threaded_mainloop *pa_threaded_mainloop_new(void) {
    pa_threaded_mainloop *m = calloc(1, sizeof *m);
    if (!m) return NULL;
    pthread_mutex_init(&m->mutex, NULL);
    pthread_cond_init(&m->told, NULL);
    pthread_condattr_t by_steady_clock;
    pthread_condattr_init(&by_steady_clock);
    pthread_condattr_setclock(&by_steady_clock, CLOCK_MONOTONIC);
    pthread_cond_init(&m->work, &by_steady_clock);
    pthread_condattr_destroy(&by_steady_clock);
    m->api.userdata = m;
    m->api.time_free = time_free;
    return m;
}

static struct job *job_new(pa_threaded_mainloop *m, enum job_kind kind) {
    struct job *j = calloc(1, sizeof *j);
    j->kind = kind;
    if (m->last) m->last->next = j; else m->first = j;
    m->last = j;
    pthread_cond_signal(&m->work);
    return j;
}

static pa_operation *operation_for(struct job *j) {
    pa_operation *o = calloc(1, sizeof *o);
    o->refs = 2; // the asker's and the job's
    o->state = PA_OPERATION_RUNNING;
    j->operation = o;
    return o;
}
pa_operation *pa_operation_ref(pa_operation *o) { o->refs++; return o; }
void pa_operation_unref(pa_operation *o) { if (o && --o->refs == 0) free(o); }
void pa_operation_cancel(pa_operation *o) { if (o->state == PA_OPERATION_RUNNING) o->state = PA_OPERATION_CANCELLED; }
int pa_operation_get_state(const pa_operation *o) { return o->state; }
void pa_operation_set_state_callback(pa_operation *o, pa_operation_notify_cb_t cb, void *userdata) { (void)o; (void)cb; (void)userdata; }

pa_context *pa_context_ref(pa_context *c) { c->refs++; return c; }
void pa_context_unref(pa_context *c) { if (c && --c->refs == 0) free(c); }
pa_stream *pa_stream_ref(pa_stream *s) { s->refs++; return s; }
static void stream_gone(pa_stream *s);
void pa_stream_unref(pa_stream *s) {
    if (!s || --s->refs > 0) return;
    stream_gone(s);
    pa_context_unref(s->context);
    free(s->held); free(s->lent); free(s);
}

static const pa_sample_spec OUR_SPEC = { PA_SAMPLE_S16LE, MIXER_RATE, 2 };
static const pa_channel_map OUR_MAP = { 2, { PA_CHANNEL_POSITION_FRONT_LEFT, PA_CHANNEL_POSITION_FRONT_RIGHT } };

static void set_context_state(pa_context *c, int state) {
    c->state = state;
    if (c->state_cb) c->state_cb(c, c->state_userdata);
}
static void set_stream_state(pa_stream *s, int state) {
    s->state = state;
    if (s->state_cb) s->state_cb(s, s->state_userdata);
}

static void run(pa_threaded_mainloop *m, struct job *j) {
    int cancelled = j->operation && j->operation->state == PA_OPERATION_CANCELLED;
    pa_context *c = j->context; pa_stream *s = j->stream;
    if (!cancelled) switch (j->kind) {
    case JOB_ONCE: ((pa_once_cb_t)j->cb)(&m->api, j->userdata); break;
    case JOB_CONTEXT_STATE: if (c->state != PA_CONTEXT_TERMINATED) set_context_state(c, j->value); break;
    case JOB_SERVER_INFO: {
        pa_server_info info = { "user", "helox", "16.1.0", "Helox", OUR_SPEC, "helox", NULL, 0, OUR_MAP };
        if (j->cb) ((pa_server_info_cb_t)j->cb)(c, &info, j->userdata);
        break;
    }
    case JOB_SINK_INFO: {
        pa_sink_info info; memset(&info, 0, sizeof info);
        info.name = "helox"; info.description = "Helox"; info.sample_spec = OUR_SPEC; info.channel_map = OUR_MAP;
        info.volume.channels = 2; info.volume.values[0] = info.volume.values[1] = PA_VOLUME_NORM;
        info.driver = "helox"; info.base_volume = PA_VOLUME_NORM; info.n_volume_steps = PA_VOLUME_NORM + 1;
        // "Flat volume": the backend then turns a stream's volume itself, in the sound it hands over.
        info.flags = PA_SINK_HARDWARE | PA_SINK_FLAT_VOLUME;
        info.latency = info.configured_latency = (pa_usec_t)MIXER_HOLDS * 1000000u / MIXER_RATE;
        if (j->cb) { ((pa_info_list_cb_t)j->cb)(c, &info, 0, j->userdata); ((pa_info_list_cb_t)j->cb)(c, NULL, 1, j->userdata); }
        break;
    }
    case JOB_NO_INFO: if (j->cb) ((pa_info_list_cb_t)j->cb)(c, NULL, 1, j->userdata); break;
    case JOB_CONTEXT_SUCCESS: if (j->cb) ((pa_context_success_cb_t)j->cb)(c, 1, j->userdata); break;
    case JOB_STREAM_STATE: if (s->state != PA_STREAM_TERMINATED) set_stream_state(s, j->value); break;
    case JOB_CORK:
        s->corked = j->value;
        // fall through
    case JOB_STREAM_SUCCESS: if (j->cb) ((pa_stream_success_cb_t)j->cb)(s, 1, j->userdata); break;
    }
    if (j->operation) {
        if (j->operation->state == PA_OPERATION_RUNNING) j->operation->state = PA_OPERATION_DONE;
        pa_operation_unref(j->operation);
    }
    if (c) pa_context_unref(c);
    if (s) pa_stream_unref(s);
    free(j);
    pthread_cond_broadcast(&m->told);
}

// ---- sound on its way out
static size_t frame_bytes(const pa_sample_spec *spec) { return (spec->format == PA_SAMPLE_FLOAT32LE ? 4 : spec->format == PA_SAMPLE_S16LE ? 2 : 1) * (size_t)spec->channels; }

// The frames the mixer still holds: it plays MIXER_RATE of them a second while it has any.
static double mixer_holds(const pa_stream *s, pa_usec_t now) {
    double holds = s->in_mixer;
    if (s->reckoned && now > s->reckoned) holds -= (double)(now - s->reckoned) * MIXER_RATE / 1e6;
    return holds > 0 ? holds : 0;
}

static int16_t sample_at(const pa_stream *s, size_t frame, unsigned channel) {
    const uint8_t *at = s->held + frame * frame_bytes(&s->spec);
    if (s->spec.channels == 1) channel = 0;
    if (s->spec.format == PA_SAMPLE_FLOAT32LE) {
        float value; memcpy(&value, at + channel * 4, 4);
        if (!(value > -1.0f)) value = -1.0f; // also what is not a number
        if (value > 1.0f) value = 1.0f;
        return (int16_t)(value * 32767.0f);
    }
    if (s->spec.format == PA_SAMPLE_S16LE) { int16_t value; memcpy(&value, at + channel * 2, 2); return value; }
    return (int16_t)(((int)at[channel] - 128) << 8);
}

// Gives the mixer up to PIECE frames of what the stream holds. Returns whether anything went.
// A stream at another rate than the mixer's (Firefox plays what it decoded at the rate it was recorded
// at, 48000 Hz for most of the web) is brought to it by drawing a line between neighbouring frames,
// which needs the frame after the one a mixer's frame falls in: the last frame held waits for the next
// lot unless the rates are the same.
static int feed(pa_stream *s, pa_usec_t now) {
    size_t bytes = frame_bytes(&s->spec), frames = s->held_bytes / bytes;
    int same = s->spec.rate == MIXER_RATE;
    double step = (double)s->spec.rate / MIXER_RATE;
    int16_t out[PIECE * 2]; size_t made = 0; double at = s->step_at;
    while (made < PIECE && (size_t)at + (same ? 0 : 1) < frames) {
        size_t frame = (size_t)at;
        if (same) {
            out[made * 2] = sample_at(s, frame, 0);
            out[made * 2 + 1] = sample_at(s, frame, 1);
        } else {
            double part = at - (double)frame;
            for (unsigned channel = 0; channel < 2; channel++) {
                double here = sample_at(s, frame, channel), next = sample_at(s, frame + 1, channel);
                out[made * 2 + channel] = (int16_t)(here + (next - here) * part);
            }
        }
        made++; at += step;
    }
    if (!made) return 0;
    double holds = mixer_holds(s, now);
    s->in_mixer = holds; s->reckoned = now;
    if (s->mixer >= 0) {
        ssize_t took = write(s->mixer, out, made * 4);
        if (took <= 0) {
            // Full (or, with a mixer whose driver has stopped, for ever: then go on without it).
            if (holds < MIXER_HOLDS) s->in_mixer = MIXER_HOLDS;
            if (!s->refused_since) s->refused_since = now;
            else if (now - s->refused_since > 3000000u) { say("the mixer takes nothing: going on without it"); close(s->mixer); s->mixer = -1; }
            return 0;
        }
        s->refused_since = 0;
        made = (size_t)took / 4;
        at = s->step_at + step * (double)made;
    } else if (holds >= MIXER_HOLDS) return 0;
    s->in_mixer += (double)made;
    size_t used = (size_t)at; if (used > frames) used = frames;
    s->step_at = at - (double)used;
    s->given += used;
    memmove(s->held, s->held + used * bytes, s->held_bytes - used * bytes);
    s->held_bytes -= used * bytes;
    return 1;
}

static size_t room(const pa_stream *s) {
    size_t bytes = frame_bytes(&s->spec);
    if (s->held_bytes >= s->attr.tlength) return 0;
    return (s->attr.tlength - s->held_bytes) / bytes * bytes;
}

static void *loop(void *arg) {
    pa_threaded_mainloop *m = arg;
    pa_threaded_mainloop_lock(m);
    while (!m->stop) {
        while (m->first) {
            struct job *j = m->first;
            m->first = j->next; if (!m->first) m->last = NULL;
            run(m, j);
        }
        pa_usec_t now = pa_rtclock_now(), next = now + 200000u;
        for (pa_time_event *e = m->timers; e;) {
            if (!e->dead && e->when <= now) {
                struct timeval at = { (time_t)(e->when / 1000000u), (suseconds_t)(e->when % 1000000u) };
                e->running = 1; e->when = UINT64_MAX; // once
                e->cb(&m->api, e, &at, e->userdata);
                e->running = 0;
                pa_time_event *done = e; e = e->next;
                if (done->dead) time_free(done);
                continue;
            }
            if (!e->dead && e->when < next) next = e->when;
            e = e->next;
        }
        int playing = 0;
        for (pa_stream *s = m->streams, *after; s; s = after) {
            after = s->next;
            if (s->state != PA_STREAM_READY || s->corked || !s->playback) continue;
            playing = 1;
            pa_stream_ref(s);
            size_t wanted = room(s);
            if (wanted >= s->attr.minreq && s->write_cb) s->write_cb(s, wanted, s->write_userdata);
            while (s->state == PA_STREAM_READY && feed(s, pa_rtclock_now())) {}
            after = s->next; // the stream may have been let go of in the call above
            pa_stream_unref(s);
        }
        if (m->first || m->stop) continue;
        now = pa_rtclock_now();
        pa_usec_t until = playing && now + 4000u < next ? now + 4000u : next;
        if (until > now) {
            struct timespec at = { (time_t)(until / 1000000u), (long)(until % 1000000u) * 1000 };
            int depth = m->depth; m->depth = 0;
            pthread_cond_timedwait(&m->work, &m->mutex, &at);
            m->owner = pthread_self(); m->depth = depth;
        }
    }
    pa_threaded_mainloop_unlock(m);
    return NULL;
}

int pa_threaded_mainloop_start(pa_threaded_mainloop *m) {
    if (m->started) return -1;
    m->stop = 0;
    if (pthread_create(&m->thread, NULL, loop, m) != 0) return -1;
    m->started = 1;
    say("started");
    return 0;
}
void pa_threaded_mainloop_stop(pa_threaded_mainloop *m) {
    if (!m->started || pa_threaded_mainloop_in_thread(m)) return;
    pthread_mutex_lock(&m->mutex); m->stop = 1; pthread_cond_signal(&m->work); pthread_mutex_unlock(&m->mutex);
    pthread_join(m->thread, NULL);
    m->started = 0;
}
void pa_threaded_mainloop_free(pa_threaded_mainloop *m) {
    pa_threaded_mainloop_stop(m);
    while (m->first) { struct job *j = m->first; m->first = j->next; pa_operation_unref(j->operation); free(j); }
    while (m->timers) { pa_time_event *e = m->timers; m->timers = e->next; free(e); }
    pthread_mutex_destroy(&m->mutex); pthread_cond_destroy(&m->told); pthread_cond_destroy(&m->work);
    free(m);
}
void pa_mainloop_api_once(pa_mainloop_api *api, pa_once_cb_t cb, void *userdata) {
    pa_threaded_mainloop *m = api->userdata;
    struct job *j = job_new(m, JOB_ONCE);
    j->cb = (void (*)(void))cb; j->userdata = userdata;
}

// ---- the "server"
const char *pa_get_library_version(void) { return "16.1.0"; }
const char *pa_strerror(int error) { return error == PA_ERR_NOTSUPPORTED ? "Not supported" : error == PA_OK ? "OK" : "Error"; }

pa_context *pa_context_new(pa_mainloop_api *api, const char *name) {
    (void)name;
    pa_context *c = calloc(1, sizeof *c);
    if (!c) return NULL;
    c->refs = 1; c->state = PA_CONTEXT_UNCONNECTED; c->loop = api->userdata;
    return c;
}
static struct job *context_job(pa_context *c, enum job_kind kind, void (*cb)(void), void *userdata) {
    struct job *j = job_new(c->loop, kind);
    j->context = pa_context_ref(c); j->cb = cb; j->userdata = userdata;
    return j;
}
int pa_context_connect(pa_context *c, const char *server, int flags, const void *api) {
    (void)server; (void)flags; (void)api;
    c->state = PA_CONTEXT_CONNECTING;
    context_job(c, JOB_CONTEXT_STATE, NULL, NULL)->value = PA_CONTEXT_READY;
    return 0;
}
void pa_context_disconnect(pa_context *c) { c->state = PA_CONTEXT_TERMINATED; }
pa_operation *pa_context_drain(pa_context *c, pa_context_notify_cb_t cb, void *userdata) { (void)c; (void)cb; (void)userdata; return NULL; }
int pa_context_get_state(const pa_context *c) { return c->state; }
int pa_context_errno(pa_context *c) { (void)c; return PA_ERR_NOTSUPPORTED; }
void pa_context_set_state_callback(pa_context *c, pa_context_notify_cb_t cb, void *userdata) { c->state_cb = cb; c->state_userdata = userdata; }
void pa_context_set_subscribe_callback(pa_context *c, pa_context_subscribe_cb_t cb, void *userdata) { (void)c; (void)cb; (void)userdata; }
pa_operation *pa_context_subscribe(pa_context *c, int mask, pa_context_success_cb_t cb, void *userdata) {
    (void)mask;
    return operation_for(context_job(c, JOB_CONTEXT_SUCCESS, (void (*)(void))cb, userdata));
}
pa_operation *pa_context_get_server_info(const pa_context *c, pa_server_info_cb_t cb, void *userdata) {
    return operation_for(context_job((pa_context *)c, JOB_SERVER_INFO, (void (*)(void))cb, userdata));
}
pa_operation *pa_context_get_sink_info_by_name(const pa_context *c, const char *name, pa_info_list_cb_t cb, void *userdata) {
    (void)name;
    return operation_for(context_job((pa_context *)c, JOB_SINK_INFO, (void (*)(void))cb, userdata));
}
pa_operation *pa_context_get_sink_info_list(const pa_context *c, pa_info_list_cb_t cb, void *userdata) {
    return operation_for(context_job((pa_context *)c, JOB_SINK_INFO, (void (*)(void))cb, userdata));
}
pa_operation *pa_context_get_source_info_list(const pa_context *c, pa_info_list_cb_t cb, void *userdata) {
    return operation_for(context_job((pa_context *)c, JOB_NO_INFO, (void (*)(void))cb, userdata));
}
pa_operation *pa_context_get_sink_input_info(const pa_context *c, uint32_t index, pa_info_list_cb_t cb, void *userdata) {
    (void)index;
    return operation_for(context_job((pa_context *)c, JOB_NO_INFO, (void (*)(void))cb, userdata));
}
pa_operation *pa_context_set_sink_input_volume(pa_context *c, uint32_t index, const pa_cvolume *volume, pa_context_success_cb_t cb, void *userdata) {
    (void)index; (void)volume;
    return operation_for(context_job(c, JOB_CONTEXT_SUCCESS, (void (*)(void))cb, userdata));
}
pa_time_event *pa_context_rttime_new(const pa_context *c, pa_usec_t when, pa_time_event_cb_t cb, void *userdata) {
    pa_threaded_mainloop *m = c->loop;
    pa_time_event *e = calloc(1, sizeof *e);
    e->loop = m; e->when = when; e->cb = cb; e->userdata = userdata;
    e->next = m->timers; m->timers = e;
    pthread_cond_signal(&m->work);
    return e;
}

// ---- small things
const char *pa_proplist_gets(void *list, const char *key) { (void)list; (void)key; return NULL; }
void *pa_xrealloc(void *at, size_t size) { return realloc(at, size); }
size_t pa_sample_size(const pa_sample_spec *spec) { return spec->format == PA_SAMPLE_FLOAT32LE ? 4 : spec->format == PA_SAMPLE_S16LE ? 2 : 1; }
size_t pa_frame_size(const pa_sample_spec *spec) { return pa_sample_size(spec) * spec->channels; }
size_t pa_usec_to_bytes(pa_usec_t time, const pa_sample_spec *spec) { return (size_t)(time * spec->rate / 1000000u) * pa_frame_size(spec); }
pa_volume_t pa_sw_volume_from_linear(double linear) {
    if (linear <= 0.0) return 0;
    double low = 0.0, high = 4.0; // the cube root, without the mathematics library
    for (int i = 0; i < 60; i++) { double mid = (low + high) / 2; if (mid * mid * mid < linear) low = mid; else high = mid; }
    return (pa_volume_t)(low * PA_VOLUME_NORM + 0.5);
}
pa_cvolume *pa_cvolume_set(pa_cvolume *volume, unsigned channels, pa_volume_t value) {
    if (channels > 32) channels = 32;
    volume->channels = (uint8_t)channels;
    for (unsigned i = 0; i < channels; i++) volume->values[i] = value;
    return volume;
}
pa_cvolume *pa_cvolume_set_balance(pa_cvolume *volume, const pa_channel_map *map, float balance) { (void)map; (void)balance; return volume; }
int pa_channel_map_can_balance(const pa_channel_map *map) { (void)map; return 0; }
pa_channel_map *pa_channel_map_init(pa_channel_map *map) { memset(map, 0, sizeof *map); return map; }
pa_channel_map *pa_channel_map_init_auto(pa_channel_map *map, unsigned channels, int def) {
    (void)def;
    if (channels < 1 || channels > 32) return NULL;
    memset(map, 0, sizeof *map);
    map->channels = (uint8_t)channels;
    if (channels == 1) map->map[0] = PA_CHANNEL_POSITION_MONO;
    else for (unsigned i = 0; i < channels; i++) map->map[i] = PA_CHANNEL_POSITION_FRONT_LEFT + (int)i;
    return map;
}

// ---- streams
pa_stream *pa_stream_new(pa_context *c, const char *name, const pa_sample_spec *spec, const pa_channel_map *map) {
    (void)name;
    if (!spec || spec->channels < 1 || spec->rate < 1000 || spec->rate > 384000 ||
        (spec->format != PA_SAMPLE_FLOAT32LE && spec->format != PA_SAMPLE_S16LE && spec->format != PA_SAMPLE_U8)) return NULL;
    pa_stream *s = calloc(1, sizeof *s);
    if (!s) return NULL;
    s->refs = 1; s->state = PA_STREAM_UNCONNECTED; s->context = pa_context_ref(c); s->spec = *spec; s->mixer = -1; s->corked = 1;
    if (map) s->map = *map; else pa_channel_map_init_auto(&s->map, spec->channels, 0);
    return s;
}
static struct job *stream_job(pa_stream *s, enum job_kind kind, void (*cb)(void), void *userdata) {
    struct job *j = job_new(s->context->loop, kind);
    j->stream = pa_stream_ref(s); j->cb = cb; j->userdata = userdata;
    return j;
}
static void stream_gone(pa_stream *s) {
    pa_threaded_mainloop *m = s->context->loop;
    for (pa_stream **at = &m->streams; *at; at = &(*at)->next) if (*at == s) { *at = s->next; break; }
    s->next = NULL;
    if (s->mixer >= 0) { close(s->mixer); s->mixer = -1; }
}
int pa_stream_connect_playback(pa_stream *s, const char *device, const pa_buffer_attr *attr, int flags, const pa_cvolume *volume, pa_stream *sync) {
    (void)device; (void)volume; (void)sync;
    pa_threaded_mainloop *m = s->context->loop;
    size_t bytes = frame_bytes(&s->spec);
    uint32_t tenth = (uint32_t)(s->spec.rate / 10 * bytes);
    s->attr.tlength = attr && attr->tlength != UINT32_MAX && attr->tlength >= bytes ? attr->tlength : tenth;
    s->attr.tlength = (uint32_t)(s->attr.tlength / bytes * bytes);
    s->attr.minreq = attr && attr->minreq != UINT32_MAX && attr->minreq >= bytes && attr->minreq <= s->attr.tlength ? attr->minreq : s->attr.tlength / 4;
    s->attr.minreq = (uint32_t)(s->attr.minreq / bytes * bytes); if (!s->attr.minreq) s->attr.minreq = (uint32_t)bytes;
    s->attr.maxlength = s->attr.tlength * 2; s->attr.prebuf = 0; s->attr.fragsize = s->attr.minreq;
    s->playback = 1; s->corked = (flags & 0x0001) != 0; // PA_STREAM_START_CORKED
    s->mixer = open("/scheme/audio", O_WRONLY | O_NONBLOCK | O_CLOEXEC);
    say("playback: %u Hz, %u channels, format %d, asks for %u bytes at a time, mixer %s", s->spec.rate, (unsigned)s->spec.channels, s->spec.format, s->attr.tlength, s->mixer >= 0 ? "open" : "missing");
    s->state = PA_STREAM_CREATING;
    s->next = m->streams; m->streams = s;
    stream_job(s, JOB_STREAM_STATE, NULL, NULL)->value = PA_STREAM_READY;
    return 0;
}
int pa_stream_connect_record(pa_stream *s, const char *device, const pa_buffer_attr *attr, int flags) {
    (void)device; (void)attr; (void)flags;
    s->state = PA_STREAM_CREATING;
    stream_job(s, JOB_STREAM_STATE, NULL, NULL)->value = PA_STREAM_FAILED; // nothing to record from
    return 0;
}
int pa_stream_disconnect(pa_stream *s) {
    stream_gone(s);
    s->state = PA_STREAM_TERMINATED;
    return 0;
}
pa_operation *pa_stream_cork(pa_stream *s, int cork, pa_stream_success_cb_t cb, void *userdata) {
    struct job *j = stream_job(s, JOB_CORK, (void (*)(void))cb, userdata);
    j->value = cork != 0;
    return operation_for(j);
}
pa_operation *pa_stream_update_timing_info(pa_stream *s, pa_stream_success_cb_t cb, void *userdata) {
    return operation_for(stream_job(s, JOB_STREAM_SUCCESS, (void (*)(void))cb, userdata));
}
pa_operation *pa_stream_set_name(pa_stream *s, const char *name, pa_stream_success_cb_t cb, void *userdata) {
    (void)name;
    return operation_for(stream_job(s, JOB_STREAM_SUCCESS, (void (*)(void))cb, userdata));
}
void pa_stream_set_state_callback(pa_stream *s, pa_stream_notify_cb_t cb, void *userdata) { s->state_cb = cb; s->state_userdata = userdata; }
void pa_stream_set_write_callback(pa_stream *s, pa_stream_request_cb_t cb, void *userdata) { s->write_cb = cb; s->write_userdata = userdata; }
void pa_stream_set_read_callback(pa_stream *s, pa_stream_request_cb_t cb, void *userdata) { (void)s; (void)cb; (void)userdata; }
int pa_stream_get_state(const pa_stream *s) { return s->state; }
pa_context *pa_stream_get_context(const pa_stream *s) { return s->context; }
const pa_sample_spec *pa_stream_get_sample_spec(const pa_stream *s) { return &s->spec; }
const pa_channel_map *pa_stream_get_channel_map(const pa_stream *s) { return &s->map; }
const pa_buffer_attr *pa_stream_get_buffer_attr(const pa_stream *s) { return &s->attr; }
const char *pa_stream_get_device_name(const pa_stream *s) { (void)s; return "helox"; }
uint32_t pa_stream_get_index(const pa_stream *s) { (void)s; return 0; }
int pa_stream_is_suspended(const pa_stream *s) { (void)s; return 0; }
int pa_stream_is_corked(const pa_stream *s) { return s->corked; }
size_t pa_stream_writable_size(const pa_stream *s) { return s->state == PA_STREAM_READY ? room(s) : (size_t)-1; }
size_t pa_stream_readable_size(const pa_stream *s) { (void)s; return 0; }
int pa_stream_peek(pa_stream *s, const void **data, size_t *bytes) { (void)s; *data = NULL; *bytes = 0; return 0; }
int pa_stream_drop(pa_stream *s) { (void)s; return 0; }
int pa_stream_begin_write(pa_stream *s, void **data, size_t *bytes) {
    size_t frame = frame_bytes(&s->spec);
    if (*bytes == (size_t)-1 || *bytes == 0) *bytes = s->attr.tlength;
    *bytes = *bytes / frame * frame;
    if (*bytes > s->lent_room) {
        void *grown = realloc(s->lent, *bytes);
        if (!grown) return -1;
        s->lent = grown; s->lent_room = *bytes;
    }
    *data = s->lent;
    return 0;
}
int pa_stream_cancel_write(pa_stream *s) { (void)s; return 0; }
int pa_stream_write(pa_stream *s, const void *data, size_t bytes, pa_free_cb_t release, int64_t offset, int seek) {
    (void)offset; (void)seek;
    if (bytes) {
        if (s->held_bytes + bytes > s->held_room) {
            size_t wanted = (s->held_bytes + bytes) * 2;
            uint8_t *grown = realloc(s->held, wanted);
            if (!grown) return -1;
            s->held = grown; s->held_room = wanted;
        }
        memcpy(s->held + s->held_bytes, data, bytes);
        s->held_bytes += bytes;
    }
    if (release) release((void *)data);
    pthread_cond_signal(&s->context->loop->work);
    return 0;
}
// The time of the sound now leaving the mixer, by the stream's own count of frames.
int pa_stream_get_time(const pa_stream *stream, pa_usec_t *time) {
    pa_stream *s = (pa_stream *)stream;
    double in_mixer = mixer_holds(s, pa_rtclock_now());
    double played = (double)s->given - in_mixer * (double)s->spec.rate / MIXER_RATE;
    pa_usec_t at = played > 0 ? (pa_usec_t)(played * 1e6 / (double)s->spec.rate) : 0;
    if (at < s->last_time) at = s->last_time;
    s->last_time = at;
    *time = at;
    return 0;
}
// How long until sound handed over now is heard.
int pa_stream_get_latency(const pa_stream *stream, pa_usec_t *time, int *negative) {
    const pa_stream *s = stream;
    double in_mixer = mixer_holds(s, pa_rtclock_now());
    double waiting = (double)(s->held_bytes / frame_bytes(&s->spec)) / (double)s->spec.rate + in_mixer / MIXER_RATE;
    *time = (pa_usec_t)(waiting * 1e6);
    if (negative) *negative = 0;
    return 0;
}
