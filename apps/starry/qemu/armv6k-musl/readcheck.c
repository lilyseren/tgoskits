// Read-only diagnostic. Send the bytes to a separate SHA-256 verifier in tmpfs.
#define _GNU_SOURCE
#include <errno.h>
#include <fcntl.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <time.h>
#include <unistd.h>

enum { BYTES = 384 * 1024 };
static unsigned char data[BYTES];

static unsigned long long micros(void) {
    struct timespec t;
    if (clock_gettime(CLOCK_MONOTONIC, &t)) { perror("clock"); exit(1); }
    return (unsigned long long)t.tv_sec * 1000000 + t.tv_nsec / 1000;
}

struct io { unsigned long long reads, sectors, writes, written; };

static int sample(struct io *s) {
    FILE *f = fopen("/proc/boot_block_io", "r");
    if (!f) return 0;
    unsigned disk;
    int n = fscanf(f, "%u %llu %llu %llu %llu", &disk, &s->reads, &s->sectors,
                   &s->writes, &s->written);
    fclose(f);
    return n == 5 && disk == 0;
}

int main(int argc, char **argv) {
    if (argc != 3) return 2;
    unsigned chunk = !strcmp(argv[2], "4") ? 4096 : 65536;
    int fd = open(argv[1], O_RDONLY);
    if (fd < 0) { perror(argv[1]); return 1; }
    memset(data, 0, BYTES);
    struct io before, after;
    int measured = sample(&before);
    unsigned long long start = micros();
    for (unsigned offset = 0; offset < BYTES;) {
        unsigned len = BYTES - offset < chunk ? BYTES - offset : chunk;
        ssize_t n = read(fd, data + offset, len);
        if (n < 0 && errno == EINTR) continue;
        if (n <= 0) { fprintf(stderr, "read failed at %u (%d)\n", offset, n ? errno : 0); return 1; }
        offset += (unsigned)n;
    }
    unsigned long long elapsed = micros() - start;
    close(fd);
    fprintf(stderr, "%llums ", elapsed / 1000);
    if (measured && sample(&after)) {
        if (after.writes || after.written || after.reads < before.reads ||
            after.sectors < before.sectors) {
            fprintf(stderr, "invalid counters or unexpected writes\n");
            return 1;
        }
        fprintf(stderr, "req=%llu sec=%llu ", after.reads - before.reads,
                after.sectors - before.sectors);
    } else {
        fprintf(stderr, "no counters ");
    }
    return fwrite(data, 1, BYTES, stdout) != BYTES || fflush(stdout) != 0;
}
