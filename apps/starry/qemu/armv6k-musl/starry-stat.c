// Single-process ARM32 sampler for the interactive StarryOS terminals.
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <time.h>
#include <unistd.h>

typedef unsigned long long Count;
struct sample {
    Count total, idle, reads, writes, busy, ms;
    unsigned long free_kib;
    int cpu, mem, disk;
};

static struct sample snapshot(void) {
    struct sample s = {0};
    struct timespec now;
    if (clock_gettime(CLOCK_MONOTONIC, &now)) { perror("clock"); exit(1); }
    s.ms = (Count)now.tv_sec * 1000 + now.tv_nsec / 1000000;
    FILE *f = fopen("/proc/stat", "r");
    if (f) {
        Count a[8] = {0};
        int n = fscanf(f, "cpu %llu %llu %llu %llu %llu %llu %llu %llu",
                       a,a+1,a+2,a+3,a+4,a+5,a+6,a+7);
        if (n >= 4) {
            for (int i = 0; i < n; i++) s.total += a[i];
            s.idle = a[3] + a[4];
            s.cpu = 1;
        }
        fclose(f);
    }
    f = fopen("/proc/meminfo", "r");
    if (f) {
        char line[160];
        while (fgets(line, sizeof line, f))
            if (sscanf(line, "MemFree: %lu", &s.free_kib) == 1) { s.mem = 1; break; }
        fclose(f);
    }
    f = fopen("/proc/boot_block_io", "r");
    if (f) {
        unsigned disk;
        Count requests, writes;
        s.disk = fscanf(f, "%u %llu %llu %llu %llu %llu", &disk, &requests,
                        &s.reads, &writes, &s.writes, &s.busy) == 6 && disk == 0;
        fclose(f);
    }
    return s;
}

int main(int argc, char **argv) {
    char *end;
    long count = 10;
    if (argc == 2) {
        count = strtol(argv[1], &end, 10);
        if (*end) count = 0;
    }
    if (argc > 2 || count < 1 || count > 3600) {
        fputs("usage: starry-stat [samples: 1..3600]\n", stderr);
        return 2;
    }
    puts("    ms  CPU%  FreeKiB  Read512 Write512 SD-busy-ms");
    fflush(stdout);
    struct sample prev = snapshot();
    while (count-- > 0) {
        if (sleep(1)) return 1;
        struct sample s = snapshot();
        printf("%6llu ", s.ms - prev.ms);
        if (s.cpu && prev.cpu && s.total > prev.total && s.idle >= prev.idle &&
            s.idle - prev.idle <= s.total - prev.total)
            printf("%5llu ", 100 - (s.idle - prev.idle)*100/(s.total - prev.total));
        else printf("   NA ");
        if (s.mem) printf("%8lu ", s.free_kib); else printf("      NA ");
        if (s.disk && prev.disk && s.reads >= prev.reads && s.writes >= prev.writes &&
            s.busy >= prev.busy)
            printf("%8llu %8llu %10llu\n", s.reads-prev.reads, s.writes-prev.writes,
                   (s.busy-prev.busy)/1000000);
        else puts("      NA       NA         NA");
        fflush(stdout);
        prev = s;
    }
    return 0;
}
