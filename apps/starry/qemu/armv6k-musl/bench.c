// Same static ARM binary in both namespaces. No writes to block devices.
#define _GNU_SOURCE
#include <errno.h>
#include <fcntl.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/mman.h>
#include <sys/stat.h>
#include <sys/wait.h>
#include <time.h>
#include <unistd.h>

enum { MIB = 1024 * 1024, SMALL = 12, CHUNK = 65536 };
static unsigned char a[MIB], b[MIB];
static volatile uint32_t sink;

static void fail(const char *what) {
    perror(what);
    exit(1);
}

static uint64_t now(void) {
    struct timespec t;
    if (clock_gettime(CLOCK_MONOTONIC, &t)) fail("clock");
    return (uint64_t)t.tv_sec * 1000000 + t.tv_nsec / 1000;
}

static void report(const char *op, unsigned count, uint64_t start) {
    printf("%s count=%u us=%llu\n", op, count, (unsigned long long)(now() - start));
}

static int transfer(int fd, int writing, unsigned bytes, unsigned chunk) {
    unsigned pos = 0;
    while (pos < bytes) {
        unsigned n = bytes - pos < chunk ? bytes - pos : chunk;
        ssize_t r = writing ? write(fd, a + pos, n) : read(fd, b + pos, n);
        if (r < 0 && errno == EINTR) continue;
        if (r <= 0) {
            if (!r) errno = EIO;
            return -1;
        }
        pos += (unsigned)r;
    }
    return 0;
}

// PhysicalBlock deliberately rejects direct byte reads. Use real library files
// outside the Bash dependency set. The first pass is not guaranteed cold.
static void library_read(const char *path, unsigned chunk) {
    const unsigned bytes = 384 * 1024;
    int fd = open(path, O_RDONLY);
    if (fd < 0) {
        printf("library unavailable path=%s errno=%d\n", path, errno);
        return;
    }
    printf("library=%s chunk=%u\n", path, chunk);
    for (int pass = 0; pass < 2; pass++) {
        uint64_t t = now();
        if (lseek(fd, 0, SEEK_SET) < 0 || transfer(fd, 0, bytes, chunk)) {
            printf("library incomplete errno=%d\n", errno);
            break;
        }
        report(pass ? "library_repeat_bytes" : "library_first_bytes", bytes, t);
        if (!pass) memcpy(a, b, bytes);
        else if (memcmp(a, b, bytes)) { puts("library mismatch"); exit(1); }
    }
    close(fd);
}

// This is system-wide, including any concurrent activity. Sample outside timers.
static long faults(void) {
    char buf[512];
    int fd = open("/proc/vmstat", O_RDONLY);
    if (fd < 0) return -1;
    ssize_t n = read(fd, buf, sizeof buf - 1);
    close(fd);
    if (n <= 0) return -1;
    buf[n] = 0;
    char *value = strstr(buf, "pgfault ");
    return value ? strtol(value + 8, NULL, 10) : -1;
}

static void pages(void) {
    uint64_t t = now();
    volatile unsigned char *area = mmap(NULL, MIB, PROT_READ | PROT_WRITE,
                                        MAP_PRIVATE | MAP_ANONYMOUS, -1, 0);
    if (area == MAP_FAILED) fail("mmap");
    report("map_bytes", MIB, t);
    for (unsigned pass = 0; pass < 2; pass++) {
        t = now();
        for (unsigned i = 0; i < MIB; i += 4096) area[i] = (unsigned char)pass;
        report(pass ? "retouch_pages" : "first_touch_pages", MIB / 4096, t);
    }
    t = now();
    if (munmap((void *)area, MIB)) fail("munmap");
    report("unmap_bytes", MIB, t);
}

static void launch(const char *path, const char *label, const char *program,
                   const char *libraries) {
    for (int i = 0; i < 3; i++) {
        long before = faults();
        uint64_t t = now();
        pid_t pid = fork();
        if (pid < 0) fail("fork");
        if (!pid) {
            if (!path) _exit(0);
            if (libraries)
                execl(path, path, "--inhibit-cache", "--library-path", libraries,
                      program, "--noprofile", "--norc", "-c", ":", (char *)0);
            else if (program) execl(path, "bash", "--noprofile", "--norc", "-c", ":", (char *)0);
            else execl(path, "bench", "child", (char *)0);
            _exit(127);
        }
        int status;
        while (waitpid(pid, &status, 0) < 0)
            if (errno != EINTR) fail("waitpid");
        if (!WIFEXITED(status) || WEXITSTATUS(status)) {
            fprintf(stderr, "%s status=%d\n", path, status);
            exit(1);
        }
        uint64_t elapsed = now() - t;
        long after = faults();
        printf("%s count=1 us=%llu system_faults=%ld\n", label, (unsigned long long)elapsed,
               before >= 0 && after >= before ? after - before : -1);
    }
}

// Caller supplies a newly created private directory. Never reuse user files.
static void files(const char *dir, const char *label) {
    printf("storage=%s\n", label);
    if (chdir(dir)) fail(dir);
    int fd = open("big", O_CREAT | O_EXCL | O_RDWR, 0600);
    if (fd < 0) fail("big");
    uint64_t t = now();
    if (transfer(fd, 1, MIB, CHUNK)) fail("write");
    report("write_bytes", MIB, t);
    t = now();
    if (fsync(fd)) fail("fsync");
    report("fsync", 1, t);
    if (close(fd)) fail("close");
    for (int i = 0; i < 2; i++) {
        fd = open("big", O_RDONLY);
        if (fd < 0) fail("reopen");
        memset(b, 0, MIB);
        t = now();
        if (transfer(fd, 0, MIB, i ? CHUNK : 4096)) fail("read");
        report(i ? "reread_64k_bytes" : "reread_4k_bytes", MIB, t);
        if (memcmp(a, b, MIB)) { puts("big mismatch"); exit(1); }
        close(fd);
    }
    fd = open("big", O_RDONLY);
    if (fd < 0) fail("map open");
    long before = faults();
    t = now();
    const volatile unsigned char *map = mmap(NULL, MIB, PROT_READ, MAP_PRIVATE, fd, 0);
    if (map == MAP_FAILED) fail("file mmap");
    report("file_map_bytes", MIB, t);
    for (int pass = 0; pass < 2; pass++) {
        t = now();
        for (unsigned i = 0; i < MIB; i += 4096) {
            if (map[i] != a[i]) { puts("map mismatch"); exit(1); }
        }
        report(pass ? "file_retouch_pages" : "file_first_touch_pages", MIB / 4096, t);
    }
    long after = faults();
    printf("file_system_faults=%ld\n", before >= 0 && after >= before ? after - before : -1);
    if (munmap((void *)map, MIB)) fail("file munmap");
    close(fd);
    if (unlink("big")) fail("unlink");
    // Same filesystem and same fd policy as the MiB test. Separate fixed
    // transaction cost from work that grows with the number of sectors.
    for (unsigned size = 4096; size <= CHUNK; size *= 16) {
        fd = open("big", O_CREAT | O_EXCL | O_RDWR, 0600);
        if (fd < 0 || transfer(fd, 1, size, size)) fail("sync sample write");
        t = now();
        if (fsync(fd)) fail("sync sample");
        report("sync_sample_bytes", size, t);
        if (close(fd) || unlink("big")) fail("sync sample cleanup");
    }
    char name[32];
    t = now();
    for (int i = 0; i < SMALL; i++) {
        snprintf(name, sizeof name, "small%d", i);
        fd = open(name, O_CREAT | O_EXCL | O_WRONLY, 0600);
        if (fd < 0 || transfer(fd, 1, 4096, 4096) || close(fd)) fail("create");
    }
    report("create_write_close_4k", SMALL, t);
    t = now();
    for (int i = 0; i < SMALL; i++) {
        snprintf(name, sizeof name, "small%d", i);
        fd = open(name, O_RDONLY);
        if (fd < 0 || transfer(fd, 0, 4096, 4096) || close(fd)) fail("small read");
        if (memcmp(a, b, 4096)) { puts("small mismatch"); exit(1); }
    }
    report("open_read_close_4k", SMALL, t);
    t = now();
    for (int i = 0; i < SMALL; i++) {
        snprintf(name, sizeof name, "small%d", i);
        if (unlink(name)) fail("unlink small");
    }
    report("unlink_4k", SMALL, t);
    if (chdir("/")) fail("chdir");
}

int main(int argc, char **argv) {
    if (argc == 2 && !strcmp(argv[1], "child")) return 0;
    if (argc != 8) return 2;
    setvbuf(stdout, NULL, _IOLBF, 0);
    printf("environment=%s\n", argv[1]);
    launch(NULL, "fork_before_buffers", NULL, NULL);
    uint32_t x = 123456789;
    uint64_t t = now();
    for (int i = 0; i < 8000000; i++) {
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
    }
    sink = x;
    report("xorshift32", 8000000, t);
    printf("checksum=%08x\n", x);
    for (unsigned i = 0; i < MIB; i++) a[i] = (unsigned char)(i ^ (i >> 12) ^ x);
    memset(b, 0, MIB);
    t = now();
    for (int i = 0; i < 16; i++) {
        memcpy(b, a, MIB);
        __asm__ volatile("" ::: "memory");
    }
    report("memcpy_bytes", 16 * MIB, t);
    t = now();
    for (int i = 0; i < 4096; i++) sink = getpid();
    report("getpid", 4096, t);
    pages();
    launch(NULL, "fork_exit", NULL, NULL);
    launch(argv[4], "exec_static_ram", NULL, NULL);
    launch(argv[7], "exec_static_ext4", NULL, NULL);
    launch("/bin/bash", "exec_bash_native", "/bin/bash", NULL);
    launch(argv[5], "exec_same_bash_ram", argv[5], NULL);
    if (!strcmp(argv[1], "rootfs"))
        launch("/lib/ld-linux-armhf.so.3", "exec_glibc_explicit_ext4", "/bin/bash", "/lib:/usr/lib");
    if (chdir(argv[2])) fail("ram cwd");
    launch(argv[6], "exec_glibc_explicit_ram", "./bash", argv[2]);
    if (chdir("/")) fail("root cwd");
    if (!strcmp(argv[1], "bootstrap")) {
        library_read("/mnt/rootfs/usr/lib/libcairo.so.2", 4096);
        library_read("/mnt/rootfs/usr/lib/libfreetype.so.6", CHUNK);
    } else {
        library_read("/usr/lib/libcairo.so.2", 4096);
        library_read("/usr/lib/libfreetype.so.6", CHUNK);
    }
    files(argv[2], "tmp");
    files(argv[3], "ext4");
    puts("phase_complete");
    return 0;
}
