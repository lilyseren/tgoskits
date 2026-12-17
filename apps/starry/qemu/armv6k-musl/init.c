/* Persistent libc userspace milestone for the original Starry process path. */
#define _GNU_SOURCE
#include <errno.h>
#include <signal.h>
#include <fcntl.h>
#include <stdio.h>
#include <stdint.h>
#include <stdlib.h>
#include <string.h>
#include <sys/auxv.h>
#include <sys/stat.h>
#include <sys/resource.h>
#include <sys/syscall.h>
#include <sys/types.h>
#include <sys/wait.h>
#include <unistd.h>

static __thread unsigned tls_value = 0x12345678;

static unsigned char alternate_stack[16384];
static volatile sig_atomic_t signal_seen;
static void signal_handler(int signo, siginfo_t *info, void *context)
{
    char local;
    if (signo == SIGUSR1 && info && context &&
        (uintptr_t)&local >= (uintptr_t)alternate_stack &&
        (uintptr_t)&local < (uintptr_t)(alternate_stack + sizeof(alternate_stack)))
        signal_seen++;
    unsigned low = 0, high = 0;
    __asm__ volatile(".fpu vfp\nvmov d0, %0, %1" : : "r"(low), "r"(high) : "d0");
}
__attribute__((target("thumb")))
static void thumb_signal_handler(int signo, siginfo_t *info, void *context)
{
    signal_handler(signo, info, context);
}
static void fail(const char *operation)
{
    printf("ARM32 musl FAIL: %s: errno=%d (%s)\n", operation, errno, strerror(errno));
    for (;;) sleep(1);
}

int main(int argc, char **argv)
{
    setvbuf(stdout, NULL, _IONBF, 0);
    if (argc == 2 && !strcmp(argv[1], "--child")) {
        if (tls_value != 0x12345678) return 91;
        printf("ARM32 musl exec child: pid=%ld TLS=%x\n", (long)getpid(), tls_value);
        return 37;
    }
    printf("ARM32 musl /init: libc startup reached main, pid=%ld\n", (long)getpid());
    if (!(getauxval(AT_HWCAP) & (1ul << 15)) ||
        strcmp((const char *)getauxval(AT_PLATFORM), "v6l")) fail("ARM auxv");
    if (tls_value != 0x12345678) fail("initial TLS");
    uintptr_t thread_pointer;
    __asm__ volatile("mrc p15, 0, %0, c13, c0, 3" : "=r"(thread_pointer));
    if ((uintptr_t)syscall(0xf0006) != thread_pointer) fail("get_tls");
    tls_value = 0x87654321;
    uid_t uid = getuid(), euid = geteuid();
    gid_t gid = getgid(), egid = getegid();
    if (uid == (uid_t)-1 || euid == (uid_t)-1 || gid == (gid_t)-1 || egid == (gid_t)-1 ||
        uid != euid || gid != egid) fail("credential queries");
    stack_t alternate = {.ss_sp = alternate_stack, .ss_size = sizeof(alternate_stack)};
    struct sigaction action = {.sa_sigaction = signal_handler, .sa_flags = SA_SIGINFO | SA_ONSTACK};
    sigemptyset(&action.sa_mask);
    if (sigaltstack(&alternate, NULL) || sigaction(SIGUSR1, &action, NULL))
        fail("signal registration");
    unsigned low = 0x12345678, high = 0xabcdef01, restored_low, restored_high;
    __asm__ volatile(".fpu vfp\nvmov d0, %0, %1" : : "r"(low), "r"(high) : "d0");
    if (raise(SIGUSR1)) fail("signal delivery");
    __asm__ volatile(".fpu vfp\nvmov %0, %1, d0" : "=r"(restored_low), "=r"(restored_high));
    if (signal_seen != 1 || restored_low != low || restored_high != high)
        fail("signal return/VFP/alternate stack");
    stack_t after;
    if (sigaltstack(NULL, &after) || (after.ss_flags & SS_ONSTACK))
        fail("signal alternate stack return");
    action.sa_sigaction = thumb_signal_handler;
    if (sigaction(SIGUSR1, &action, NULL) || raise(SIGUSR1) || signal_seen != 2)
        fail("Thumb signal handler return");
    puts("ARM32 musl: signal handler altstack VFP return PASS");
    unsigned limits[3] = {0, 0, 0xa5a5a5a5};
    if (syscall(SYS_ugetrlimit, RLIMIT_CORE, limits) || limits[2] != 0xa5a5a5a5)
        fail("ugetrlimit wire size");
    unsigned saved[2] = {limits[0], limits[1]};
    unsigned temporary[2] = {0, saved[1]};
    if (syscall(SYS_setrlimit, RLIMIT_CORE, temporary) ||
        syscall(SYS_ugetrlimit, RLIMIT_CORE, limits) || limits[0] != 0 ||
        limits[1] != saved[1]) fail("setrlimit shared state");
    if (syscall(SYS_setrlimit, RLIMIT_CORE, saved) ||
        syscall(76 /* ARM old_getrlimit, omitted by musl headers */, RLIMIT_CORE, limits) ||
        limits[0] != (saved[0] > 0x7fffffffU ? 0x7fffffffU : saved[0]) ||
        limits[1] != (saved[1] > 0x7fffffffU ? 0x7fffffffU : saved[1]))
        fail("old getrlimit clamp");
    errno = 0;
    if (syscall(SYS_setrlimit, 0xffffffffU, NULL) != -1 || errno != EFAULT)
        fail("setrlimit copy before resource validation");
    puts("ARM32 musl: native resource limits PASS");
    char *buffer = malloc(8192);
    if (!buffer) fail("malloc");
    memset(buffer, 0x5a, 8192);
    if (buffer[4096] != 0x5a) fail("allocated memory");
    free(buffer);
    int fd = open("/tmp/musl-user-file", O_CREAT | O_RDWR | O_TRUNC, 0644);
    if (fd < 0) fail("open");
    const char payload[] = "Original Starry VFS from ARM32 musl\n";
    if (write(fd, payload, sizeof(payload)-1) != sizeof(payload)-1) fail("write file");
    struct stat info;
    if (fstat(fd, &info) || info.st_size != sizeof(payload)-1) fail("fstat");
    if (stat("/tmp/musl-user-file", &info) || !S_ISREG(info.st_mode)) fail("stat");
    _Alignas(8) unsigned char legacy[112];
    memset(legacy, 0xa5, sizeof(legacy));
    if (syscall(SYS_stat64, "/tmp/musl-user-file", legacy) ||
        syscall(SYS_lstat64, "/tmp/musl-user-file", legacy) ||
        syscall(SYS_fstat64, fd, legacy) ||
        syscall(SYS_fstatat64, fd, "", legacy, AT_EMPTY_PATH)) fail("native stat64 calls");
    int64_t native_size;
    memcpy(&native_size, legacy + 48, sizeof(native_size));
    if (native_size != sizeof(payload)-1 || legacy[104] != 0xa5 ||
        legacy[8] || legacy[40] || legacy[44] || legacy[60]) fail("native stat64 wire layout");
    off_t distant = (off_t)0x123456789LL;
    if (lseek(fd, distant, SEEK_SET) != distant || lseek(fd, 0, SEEK_CUR) != distant)
        fail("64-bit file offset");
    errno = 0;
    if (syscall(SYS_lseek, fd, 0, SEEK_CUR) != -1 || errno != EOVERFLOW)
        fail("legacy lseek overflow");
    buffer = malloc(sizeof(payload));
    if (!buffer) fail("read buffer allocation");
    if (lseek(fd, 0, SEEK_SET) || read(fd, buffer, sizeof(payload)-1) != sizeof(payload)-1)
        fail("seek/read file");
    if (memcmp(buffer, payload, sizeof(payload)-1)) fail("file bytes");
    free(buffer);
    if (close(fd)) fail("close");
    printf("ARM32 musl: TLS, malloc, file I/O and metadata ready\n");
    pid_t malformed = fork();
    if (malformed < 0) fail("bad signal frame fork");
    if (!malformed) { syscall(SYS_rt_sigreturn); _exit(95); }
    int malformed_status;
    if (waitpid(malformed, &malformed_status, 0) != malformed ||
        !WIFSIGNALED(malformed_status) || WTERMSIG(malformed_status) != SIGSEGV)
        fail("bad signal frame termination");
    puts("ARM32 musl: malformed signal frame rejected PASS");
    pid_t child = fork();
    if (child < 0) fail("fork");
    if (!child) {
        if (tls_value != 0x87654321) _exit(92);
        tls_value = 0xabcdef01;
        char *const arguments[] = {"/bin/hello", "--child", NULL};
        execve(arguments[0], arguments, environ);
        _exit(93);
    }
    int status = 0;
    if (waitpid(child, &status, 0) != child || !WIFEXITED(status) || WEXITSTATUS(status) != 37)
        fail("wait/exec child status");
    if (tls_value != 0x87654321) fail("fork TLS isolation");
#ifdef WITH_SHELLS
    const char *shells[] = {"/bin/busybox", "/bin/bash"};
    for (unsigned i = 0; i < 2; i++) {
        child = fork();
        if (child < 0) fail("shell fork");
        if (!child) {
            char *arguments[] = {(char *)shells[i],
                i == 0 ? "ash" : "/etc/shell-milestone.sh",
                i == 0 ? "/etc/shell-milestone.sh" : NULL, NULL};
            char *environment[] = {"PATH=/bin", "HOME=/root", "TERM=linux", NULL};
            execve(shells[i], arguments, environment);
            _exit(94);
        }
        if (waitpid(child, &status, 0) != child || !WIFEXITED(status) || WEXITSTATUS(status)) {
            printf("ARM32 shell process failed: %s wait status=%#x\n", shells[i], status);
            fail(i == 0 ? "BusyBox shell" : "Bash shell");
        }
    }
#endif
    for (;;) {
#ifdef WITH_SHELLS
        puts("STARRY_ARM32_BUSYBOX_BASH_MILESTONE_PASS");
#endif
        puts("StarryOS ARM32 musl /init: libc TLS VFS fork exec wait PASS");
        sleep(1);
    }
}
