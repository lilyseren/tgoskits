#define _GNU_SOURCE
#include <sys/epoll.h>
#include <sys/syscall.h>
#include <sys/wait.h>
#include <sys/timerfd.h>
#include <poll.h>
#include <string.h>
#include <stdint.h>
#include <stdio.h>
#include <unistd.h>
#include <errno.h>
static int failures;
static void check(int ok,const char *name) {
    if(!ok){printf("ABI FAIL %s errno=%d\n",name,errno);failures++;}
}
static void timer_abi(void) {
    struct old_timer { int32_t interval_sec, interval_nsec, value_sec, value_nsec; };
    struct old_timer arm={0,0,0,20000000};
    struct { struct old_timer value; uint32_t guard[4]; } previous={{7,7,7,7},{0xdeadbeef,0xdeadbeef,0xdeadbeef,0xdeadbeef}};
    struct { struct old_timer value; uint32_t guard[4]; } out={{0,0,0,0},{0xdeadbeef,0xdeadbeef,0xdeadbeef,0xdeadbeef}};
    int fd=timerfd_create(CLOCK_MONOTONIC,TFD_NONBLOCK);
    check(fd>=0,"create timerfd"); if(fd<0)return;
    check(syscall(SYS_timerfd_settime,fd,0,&arm,&previous.value)==0,"time32 arm");
    check(previous.value.interval_sec==0 && previous.value.interval_nsec==0 && previous.value.value_sec==0 && previous.value.value_nsec==0 && previous.guard[0]==0xdeadbeef,"time32 previous layout");
    check(syscall(SYS_timerfd_gettime,fd,&out.value)==0 && out.guard[0]==0xdeadbeef && out.value.value_nsec>=0 && out.value.value_nsec<1000000000,"time32 get layout guard");
    struct pollfd ready={fd,POLLIN,0}; uint64_t ticks=0;
    check(poll(&ready,1,1000)==1 && read(fd,&ticks,8)==8 && ticks>0,"time32 timer readiness");
    struct { int64_t interval_sec,interval_nsec,value_sec,value_nsec; } wide={0,0,0,20000000},wide_out;
    check(syscall(411,fd,0,&wide,NULL)==0,"time64 arm");
    check(syscall(410,fd,&wide_out)==0 && wide_out.value_nsec>=0 && wide_out.value_nsec<1000000000,"time64 get");
    arm.value_nsec=1000000000; errno=0;
    check(syscall(SYS_timerfd_settime,-1,0,&arm,NULL)==-1 && errno==EINVAL,"invalid time precedes invalid fd");
    errno=0;check(syscall(SYS_timerfd_settime,-1,8,NULL,NULL)==-1 && errno==EFAULT,"input copy precedes flags and fd");
    close(fd);
}
int main(void) {
    struct { uint64_t current, maximum; } child_limit={0,0};
    check(syscall(SYS_prlimit64,0,6,NULL,&child_limit)==0 && child_limit.current>0,
          "initial child limit is not zero");
    timer_abi();
    check(syscall(SYS_setresuid32,-1,0,-1)==0,"setresuid32 unchanged");
    check(syscall(SYS_setresgid32,-1,0,-1)==0,"setresgid32 unchanged");
    int ep=epoll_create1(0),p[2]={-1,-1};
    check(ep>=0 && pipe(p)==0,"create epoll and pipe");
    if(ep>=0 && p[0]>=0 && p[1]>=0) {
        struct epoll_event in={.events=EPOLLIN,.data.u64=UINT64_C(0x123456789abcdef0)},out;
        check(epoll_ctl(ep,EPOLL_CTL_ADD,p[0],&in)==0,"register pipe");
        check(syscall(SYS_epoll_wait,ep,&out,1,0)==0,"empty epoll timeout");
        check(write(p[1],"x",1)==1,"write pipe");
        check(syscall(SYS_epoll_wait,ep,&out,1,1000)==1 && out.data.u64==in.data.u64 && (out.events&EPOLLIN),"ready epoll data");
        errno=0;check(syscall(SYS_epoll_wait,ep,&out,0,0)==-1 && errno==EINVAL,"epoll zero maxevents");
        errno=0;check(syscall(SYS_epoll_wait,-1,&out,1,0)==-1 && errno==EBADF,"epoll bad fd");
        close(ep);close(p[0]);close(p[1]);
    }
    pid_t child=fork();
    if(child==0) {
        if(syscall(SYS_setresgid32,1234,1234,1234)<0 || syscall(SYS_setresuid32,1234,1234,1234)<0)_exit(2);
        if(getuid()!=1234 || getgid()!=1234)_exit(3);
        errno=0;if(syscall(SYS_setresuid32,-1,0,-1)!=-1 || errno!=EPERM)_exit(4);
        errno=0;if(syscall(SYS_setresgid32,-1,0,-1)!=-1 || errno!=EPERM)_exit(5);
        _exit(0);
    }
    int status=0;check(child>0 && waitpid(child,&status,0)==child && WIFEXITED(status) && WEXITSTATUS(status)==0,"credential transition and denied regain");
    printf("ARM32_ABI_PROBE_%s\n",failures?"FAIL":"PASS");
    return failures?1:0;
}
