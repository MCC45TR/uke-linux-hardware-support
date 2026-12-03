// SPDX-License-Identifier: MIT
#include <assert.h>
#include <errno.h>
#include <fcntl.h>
#include <signal.h>
#include <stdbool.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/stat.h>
#include <sys/types.h>
#include <sys/wait.h>
#include <unistd.h>
#include <wayland-server.h>

struct observations {
    unsigned sessions;
    unsigned opens;
    unsigned closes;
    unsigned reads;
    unsigned writes;
    unsigned turns[2];
};

struct fixture {
    struct wl_display *display;
    struct wl_resource *panel;
    struct wl_event_source *timer;
    const char *active;
    const char *trace;
    pid_t child;
    unsigned phase;
    unsigned ticks;
    unsigned prior_sessions;
    unsigned prior_reads;
    bool success;
};

static void release_output(struct wl_client *client, struct wl_resource *resource) {
    (void)client;
    wl_resource_destroy(resource);
}

static const struct wl_output_interface output = { .release = release_output };

static void destroy_output(struct wl_resource *resource) {
    struct fixture *fixture = wl_resource_get_user_data(resource);
    if (fixture->panel == resource)
        fixture->panel = NULL;
}

static void transform(struct wl_resource *panel, int rotation) {
    wl_output_send_geometry(panel, 0, 0, 237, 158, WL_OUTPUT_SUBPIXEL_UNKNOWN,
        "fixture", "screen", rotation);
}

static void bind_output(struct wl_client *client, void *data, uint32_t version, uint32_t id) {
    struct fixture *fixture = data;
    assert(version == 4 && !fixture->panel);
    fixture->panel = wl_resource_create(client, &wl_output_interface, (int)version, id);
    assert(fixture->panel);
    wl_resource_set_implementation(fixture->panel, &output, fixture, destroy_output);
    wl_output_send_name(fixture->panel, "DSI-1");
    wl_output_send_mode(fixture->panel, WL_OUTPUT_MODE_CURRENT, 3200, 2136, 60000);
    transform(fixture->panel, WL_OUTPUT_TRANSFORM_90);
    // No routing is allowed until a wl_output.done event commits these fields.
}

static void set_active(const char *path, char value) {
    const int fd = open(path, O_WRONLY | O_CREAT | O_NOFOLLOW | O_CLOEXEC, 0600);
    assert(fd >= 0);
    assert(pwrite(fd, &value, 1, 0) == 1);
    assert(close(fd) == 0);
}

static struct observations observe(const char *path) {
    struct observations result = {0};
    FILE *input = fopen(path, "re");
    assert(input);
    char line[80];
    while (fgets(line, sizeof(line), input)) {
        char operation[16];
        unsigned value;
        assert(sscanf(line, "%15s %u", operation, &value) == 2);
        if (!strcmp(operation, "session"))
            result.sessions++;
        else if (!strcmp(operation, "open"))
            result.opens++;
        else if (!strcmp(operation, "close"))
            result.closes++;
        else if (!strcmp(operation, "read"))
            result.reads++;
        else {
            assert(!strcmp(operation, "write") && result.writes < 2);
            result.turns[result.writes++] = value;
        }
    }
    assert(fclose(input) == 0);
    return result;
}

static int tick(void *data) {
    struct fixture *fixture = data;
    int status;
    const pid_t ended = waitpid(fixture->child, &status, WNOHANG);
    if (ended == fixture->child) {
        fixture->child = -1;
        fixture->success = fixture->phase == 8 && WIFEXITED(status) && WEXITSTATUS(status) == 0;
        wl_display_terminate(fixture->display);
        return 0;
    }
    assert(ended == 0);
    if (++fixture->ticks >= 400) {
        wl_display_terminate(fixture->display);
        return 0;
    }
    const struct observations state = observe(fixture->trace);
    switch (fixture->phase) {
    case 0:
        if (fixture->panel && state.sessions) {
            assert(!state.opens && !state.writes);
            fixture->prior_sessions = state.sessions;
            wl_output_send_done(fixture->panel);
            fixture->phase++;
        }
        break;
    case 1:
        if (state.sessions > fixture->prior_sessions) {
            assert(!state.opens && !state.writes);
            set_active(fixture->active, '1');
            fixture->phase++;
        }
        break;
    case 2:
        if (state.writes == 1 && state.reads >= 2) {
            assert(state.turns[0] == 1 && state.opens == 1);
            fixture->prior_sessions = state.sessions;
            transform(fixture->panel, WL_OUTPUT_TRANSFORM_180);
            fixture->phase++;
        }
        break;
    case 3:
        if (state.sessions > fixture->prior_sessions) {
            assert(state.writes == 1);
            wl_output_send_done(fixture->panel);
            fixture->phase++;
        }
        break;
    case 4:
        if (state.writes == 2 && state.reads >= 4) {
            assert(state.turns[1] == 2 && state.opens == 1);
            fixture->prior_reads = state.reads;
            set_active(fixture->active, '0');
            fixture->phase++;
        }
        break;
    case 5:
        if (state.closes == 1) {
            assert(state.writes == 2);
            set_active(fixture->active, '1');
            fixture->phase++;
        }
        break;
    case 6:
        if (state.opens == 2 && state.reads > fixture->prior_reads) {
            assert(state.writes == 2);
            transform(fixture->panel, WL_OUTPUT_TRANSFORM_FLIPPED);
            wl_output_send_done(fixture->panel);
            fixture->phase++;
        }
        break;
    case 7:
        if (state.closes == 2) {
            assert(state.writes == 2);
            assert(kill(fixture->child, SIGTERM) == 0);
            fixture->phase++;
        }
        break;
    default:
        break;
    }
    wl_display_flush_clients(fixture->display);
    assert(wl_event_source_timer_update(fixture->timer, 15) == 0);
    return 0;
}

int main(int argc, char **argv) {
    assert(argc == 5);
    assert(argv[1][0] == '/' && argv[2][0] == '/' && argv[3][0] == '/' && argv[4][0] == '/');
    const char *runtime = getenv("XDG_RUNTIME_DIR");
    assert(runtime && runtime[0] == '/');
    const int empty = open(argv[4], O_CREAT | O_EXCL | O_WRONLY | O_NOFOLLOW | O_CLOEXEC, 0600);
    assert(empty >= 0 && close(empty) == 0);
    set_active(argv[3], '0');
    struct fixture fixture = { .active = argv[3], .trace = argv[4], .child = -1 };
    fixture.display = wl_display_create();
    assert(fixture.display);
    const char *socket = wl_display_add_socket_auto(fixture.display);
    assert(socket);
    assert(wl_global_create(fixture.display, &wl_output_interface, 4, &fixture, bind_output));
    fixture.timer = wl_event_loop_add_timer(wl_display_get_event_loop(fixture.display), tick, &fixture);
    assert(fixture.timer && wl_event_source_timer_update(fixture.timer, 15) == 0);
    fixture.child = fork();
    assert(fixture.child >= 0);
    if (!fixture.child) {
        assert(unsetenv("WAYLAND_SOCKET") == 0);
        assert(setenv("WAYLAND_DISPLAY", socket, 1) == 0);
        assert(setenv("XDG_SESSION_TYPE", "wayland", 1) == 0);
        assert(setenv("LD_PRELOAD", argv[2], 1) == 0);
        assert(setenv("UKE_SPEAKER_TEST_ACTIVE", argv[3], 1) == 0);
        assert(setenv("UKE_SPEAKER_TEST_TRACE", argv[4], 1) == 0);
        execl(argv[1], argv[1], (char *)NULL);
        _exit(2);
    }
    wl_display_run(fixture.display);
    if (fixture.child > 0) {
        assert(kill(fixture.child, SIGKILL) == 0);
        assert(waitpid(fixture.child, NULL, 0) == fixture.child);
    }
    wl_event_source_remove(fixture.timer);
    wl_display_destroy_clients(fixture.display);
    wl_display_destroy(fixture.display);
    if (!fixture.success) {
        fprintf(stderr, "Speaker orientation fixture stopped at phase %u\n", fixture.phase);
        return 1;
    }
    puts("Rust speaker orientation wire: real Wayland commits, logind wakeups, aggregate ALSA readback and protected teardown passed");
    return 0;
}
