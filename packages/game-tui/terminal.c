// The Eidos loop owns the simulation, input policy, drawing and frame diff.
// This adapter translates a fixed viewport into terminal coordinates.
#ifndef _WIN32
#define _POSIX_C_SOURCE 200809L
#endif
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#ifdef _WIN32
#define WIN32_LEAN_AND_MEAN
#include <windows.h>
static HANDLE in_handle, out_handle;
static DWORD old_in, old_out;
static int64_t now_ms(void) { return (int64_t)GetTickCount64(); }
static void delay(int ms) { Sleep((DWORD)ms); }
static int dimensions(int *cols, int *rows) {
    CONSOLE_SCREEN_BUFFER_INFO info;
    if (!GetConsoleScreenBufferInfo(out_handle, &info)) return 0;
    *cols = info.srWindow.Right - info.srWindow.Left + 1;
    *rows = info.srWindow.Bottom - info.srWindow.Top + 1;
    return 1;
}
#else
#include <signal.h>
#include <termios.h>
#include <time.h>
#include <unistd.h>
#include <sys/ioctl.h>
static struct termios original;
static volatile sig_atomic_t interrupted;
static void stop(int sig) { interrupted = sig; }
static int64_t now_ms(void) {
    struct timespec ts;
    clock_gettime(CLOCK_MONOTONIC, &ts);
    return (int64_t)ts.tv_sec * 1000 + ts.tv_nsec / 1000000;
}
static void delay(int ms) {
    struct timespec ts = {ms / 1000, (ms % 1000) * 1000000L};
    nanosleep(&ts, NULL);
}
static int dimensions(int *cols, int *rows) {
    struct winsize size;
    if (ioctl(STDOUT_FILENO, TIOCGWINSZ, &size)) return 0;
    *cols = size.ws_col;
    *rows = size.ws_row;
    return 1;
}
#endif

static int active, width, height, period, left, top, last_style, next_column, last_row;
static int64_t deadline;
static int keys[128], head, count;
static void enqueue(int code) {
    if (code >= 'A' && code <= 'Z') code += 'a' - 'A';
    if (code && count < 128) keys[count++] = code;
}
int32_t tui_key(void) { return head < count ? keys[head++] : 0; }

static int collect(void) {
    head = count = 0;
#ifdef _WIN32
    INPUT_RECORD records[128];
    DWORD available, n;
    if (!GetNumberOfConsoleInputEvents(in_handle, &available)) return 0;
    if (!available) return 1;
    if (!ReadConsoleInputW(in_handle, records, 128, &n)) return 0;
    for (DWORD i = 0; i < n; ++i) {
        KEY_EVENT_RECORD k = records[i].Event.KeyEvent;
        if (records[i].EventType != KEY_EVENT || !k.bKeyDown) continue;
        switch (k.wVirtualKeyCode) {
            case VK_UP: enqueue(256); break;
            case VK_RIGHT: enqueue(257); break;
            case VK_DOWN: enqueue(258); break;
            case VK_LEFT: enqueue(259); break;
            default: if (k.uChar.UnicodeChar < 128) enqueue(k.uChar.UnicodeChar);
        }
    }
#else
    static int escape;
    unsigned char buf[128];
    ssize_t n = read(STDIN_FILENO, buf, sizeof buf);
    if (interrupted || n < 0) return 0;
    for (ssize_t i = 0; i < n; i++) {
        int c = buf[i];
        if (c == 27) { escape = 1; continue; }
        if (escape == 1 && (c == '[' || c == 'O')) { escape = 2; continue; }
        if (escape == 2 && c >= 0x30 && c <= 0x3f) continue;
        if (escape == 2) {
            if (c >= 'A' && c <= 'D') enqueue(256 + (int[]){0,2,1,3}[c-'A']);
        } else if (c < 128) enqueue(c == '\n' ? 13 : c);
        escape = 0;
    }
#endif
    return 1;
}

void tui_close(void) {
    if (!active) return;
    active = 0;
    fputs("\033[0m\033[?25h\033[?1049l", stdout);
    fflush(stdout);
#ifdef _WIN32
    SetConsoleMode(in_handle, old_in);
    SetConsoleMode(out_handle, old_out);
#else
    tcsetattr(STDIN_FILENO, TCSANOW, &original);
    signal(SIGINT, SIG_DFL);
    signal(SIGTERM, SIG_DFL);
    signal(SIGHUP, SIG_DFL);
#endif
}

int32_t tui_open(int32_t w, int32_t h, int32_t ms) {
    if (active || w <= 0 || h <= 0 || ms < 1 || ms > 1000) return 0;
#ifdef _WIN32
    in_handle = GetStdHandle(STD_INPUT_HANDLE);
    out_handle = GetStdHandle(STD_OUTPUT_HANDLE);
    if (!GetConsoleMode(in_handle, &old_in) || !GetConsoleMode(out_handle, &old_out)) return 0;
    DWORD mode = (old_in | ENABLE_EXTENDED_FLAGS) &
        ~(ENABLE_LINE_INPUT | ENABLE_ECHO_INPUT | ENABLE_QUICK_EDIT_MODE |
          ENABLE_PROCESSED_INPUT | ENABLE_VIRTUAL_TERMINAL_INPUT);
    if (!SetConsoleMode(in_handle, mode)) return 0;
    if (!SetConsoleMode(out_handle, old_out | ENABLE_PROCESSED_OUTPUT | ENABLE_VIRTUAL_TERMINAL_PROCESSING)) {
        SetConsoleMode(in_handle, old_in);
        return 0;
    }
#else
    if (!isatty(STDOUT_FILENO) || tcgetattr(STDIN_FILENO, &original)) return 0;
    struct termios raw = original;
    raw.c_lflag &= ~(ICANON | ECHO | ISIG);
    raw.c_iflag &= ~(IXON | ICRNL);
    raw.c_cc[VMIN] = raw.c_cc[VTIME] = 0;
    if (tcsetattr(STDIN_FILENO, TCSANOW, &raw)) return 0;
    interrupted = 0;
    signal(SIGINT, stop);
    signal(SIGTERM, stop);
    signal(SIGHUP, stop);
#endif
    active = 1;
    atexit(tui_close);
    width = w;
    height = h;
    period = ms;
    left = top = -1;
    deadline = now_ms();
    fputs("\033[?1049h\033[?25l", stdout);
    return 1;
}

int32_t tui_wait(void) {
    for (;;) {
        int64_t remaining = deadline - now_ms();
        if (remaining > 0) delay((int)remaining);
        deadline += period;
        if (deadline < now_ms()) deadline = now_ms() + period;
        int cols, rows;
        if (ferror(stdout) || !collect() || !dimensions(&cols, &rows)) return -1;
        if (cols < width || rows < height) {
            if (left != -2) {
                printf("\033[0m\033[2J\033[HResize to %d x %d  [Q] quit", width, height);
                fflush(stdout);
                left = -2;
            }
            while (head < count) {
                int c = tui_key();
                if (c == 'q' || c == 3) return -1;
            }
            continue;
        }
        int x = (cols - width) / 2, y = (rows - height) / 2;
        if (left == x && top == y) return 0;
        left = x;
        top = y;
        last_style = last_row = -1;
        fputs("\033[0m\033[2J", stdout);
        return 1;
    }
}

void tui_write(int32_t i, int32_t cell) {
    if (i < 0 || i >= width * height) return;
    int x = i % width, y = i / width, glyph = cell & 255;
    int style = (cell >> 8) & 65535;
    if (y != last_row || x != next_column) printf("\033[%d;%dH", top+y+1, left+x+1);
    if (style != last_style) printf("\033[38;5;%d;48;5;%dm", style & 255, style >> 8);
    putchar(glyph >= 32 && glyph <= 126 ? glyph : '?');
    last_row = y;
    next_column = x + 1;
    last_style = style;
}

void tui_flush(void) { fflush(stdout); }

void tui_ascii(int32_t ch) {
    if (ch == 10 || (ch >= 32 && ch <= 126)) putchar(ch);
}
