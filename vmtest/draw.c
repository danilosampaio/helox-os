/* Draws with whatever Mesa finds: gltest DEVICE|- [FRAMES [SIZE [WORK]]]. DEVICE is a card's file; "-" is the processor.
 * Says who drew, checks the picture's points against what they must be, and the time it took. */
#include <EGL/egl.h>
#include <EGL/eglext.h>
#include <GLES2/gl2.h>
#include <fcntl.h>
#include <gbm.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <time.h>
#include <unistd.h>
#ifndef EGL_PLATFORM_SURFACELESS_MESA
#define EGL_PLATFORM_SURFACELESS_MESA 0x31DD
#endif
static double now(void) { struct timespec t; clock_gettime(CLOCK_MONOTONIC, &t); return t.tv_sec + t.tv_nsec / 1e9; }
static void no(const char *what) { printf("BAD %s (egl %x, gl %x)\n", what, eglGetError(), 0); exit(1); }
static GLuint shader(GLenum kind, const char *text) {
    GLuint s = glCreateShader(kind); GLint ok; glShaderSource(s, 1, &text, 0); glCompileShader(s); glGetShaderiv(s, GL_COMPILE_STATUS, &ok);
    if (!ok) { char log[2000]; glGetShaderInfoLog(s, sizeof log, 0, log); printf("%s\n", log); no("shader"); }
    return s;
}
int main(int n, char **a) {
    const char *device = n > 1 ? a[1] : "-"; int frames = n > 2 ? atoi(a[2]) : 60, size = n > 3 ? atoi(a[3]) : 1024, work = n > 4 ? atoi(a[4]) : 64;
    setvbuf(stdout, 0, _IONBF, 0);
    EGLDisplay d;
    PFNEGLGETPLATFORMDISPLAYEXTPROC get = (void *)eglGetProcAddress("eglGetPlatformDisplayEXT");
    if (!get) no("eglGetPlatformDisplayEXT");
    if (strcmp(device, "-")) {
        int fd = open(device, O_RDWR); if (fd < 0) { perror(device); return 1; }
        struct gbm_device *g = gbm_create_device(fd); if (!g) no("gbm_create_device");
        printf("gbm: %s\n", gbm_device_get_backend_name(g));
        d = get(EGL_PLATFORM_GBM_KHR, g, 0);
    } else d = get(EGL_PLATFORM_SURFACELESS_MESA, EGL_DEFAULT_DISPLAY, 0);
    EGLint major, minor; if (!eglInitialize(d, &major, &minor)) no("eglInitialize");
    eglBindAPI(EGL_OPENGL_ES_API);
    EGLint want[] = {EGL_RENDERABLE_TYPE, EGL_OPENGL_ES2_BIT, EGL_SURFACE_TYPE, 0, EGL_NONE}, count = 0; EGLConfig c = 0;
    eglChooseConfig(d, want, &c, 1, &count);
    EGLint v[] = {EGL_CONTEXT_CLIENT_VERSION, 2, EGL_NONE};
    EGLContext x = eglCreateContext(d, c, EGL_NO_CONTEXT, v); if (!x) no("eglCreateContext");
    if (!eglMakeCurrent(d, EGL_NO_SURFACE, EGL_NO_SURFACE, x)) no("eglMakeCurrent");
    printf("EGL %d.%d; %s; %s\n", major, minor, glGetString(GL_RENDERER), glGetString(GL_VERSION));
    GLuint f, t; glGenFramebuffers(1, &f); glBindFramebuffer(GL_FRAMEBUFFER, f); glGenTextures(1, &t); glBindTexture(GL_TEXTURE_2D, t);
    glTexImage2D(GL_TEXTURE_2D, 0, GL_RGBA, size, size, 0, GL_RGBA, GL_UNSIGNED_BYTE, 0);
    glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MIN_FILTER, GL_NEAREST);
    glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_TEXTURE_2D, t, 0);
    if (glCheckFramebufferStatus(GL_FRAMEBUFFER) != GL_FRAMEBUFFER_COMPLETE) no("framebuffer");
    char fs[900]; snprintf(fs, sizeof fs, "precision highp float; uniform float time; varying vec2 p; void main() { float s = 0.0; for (int i = 0; i < %d; i++) s += sin(p.x * float(i) + time) * cos(p.y * float(i) - time);"
        " gl_FragColor = vec4(p.x * 0.5 + 0.5, p.y * 0.5 + 0.5, clamp(s, 0.0, 1.0) * 0.5, 1.0); }", work);
    GLuint g = glCreateProgram(); glAttachShader(g, shader(GL_VERTEX_SHADER, "attribute vec2 at; varying vec2 p; void main() { p = at; gl_Position = vec4(at, 0.0, 1.0); }")); glAttachShader(g, shader(GL_FRAGMENT_SHADER, fs));
    glBindAttribLocation(g, 0, "at"); glLinkProgram(g); GLint ok; glGetProgramiv(g, GL_LINK_STATUS, &ok); if (!ok) no("program"); glUseProgram(g);
    static const float square[] = {-1, -1, 1, -1, -1, 1, 1, 1}; glVertexAttribPointer(0, 2, GL_FLOAT, 0, 0, square); glEnableVertexAttribArray(0); glViewport(0, 0, size, size);
    unsigned char *all = malloc(size * size * 4); double start = now();
    for (int i = 0; i < frames; i++) { glUniform1f(glGetUniformLocation(g, "time"), i * 0.1f); glDrawArrays(GL_TRIANGLE_STRIP, 0, 4); glReadPixels(i % size, 0, 1, 1, GL_RGBA, GL_UNSIGNED_BYTE, all); }
    double drawn = now() - start; glReadPixels(0, 0, size, size, GL_RGBA, GL_UNSIGNED_BYTE, all); double read = now() - start - drawn;
    int bad = 0; for (int y = 0; y < size; y += 7) for (int i = 0; i < size; i += 7) { unsigned char *q = all + (y * size + i) * 4; int r = (i + 0.5) * 255 / size, e = (y + 0.5) * 255 / size; if (abs(q[0] - r) > 1 || abs(q[1] - e) > 1 || q[3] != 255) bad++; }
    printf("%s: %d points wrong, gl error %x; %d frames of %dx%d in %.3f s (%.1f a second); whole picture read in %.1f ms\n", bad ? "BAD" : "ok", bad, glGetError(), frames, size, size, drawn, frames / drawn, read * 1000);
    return bad != 0;
}
