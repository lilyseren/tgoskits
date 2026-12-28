/* A user-space keyboard and PTY frontend for the original kernel.
 * Only standard device, PTY and process interfaces are used.
 */
#define _GNU_SOURCE
#include <sys/types.h>
#include <sys/socket.h>
#include <sys/un.h>
#include <sys/ioctl.h>
#include <sys/wait.h>
#include <fcntl.h>
#include <unistd.h>
#include <termios.h>
#include <poll.h>
#include <stdio.h>
#include <stdlib.h>
#include <stdint.h>
#include <string.h>
#include <errno.h>
#include <ctype.h>
#include <signal.h>
#include <sys/mman.h>
#include <time.h>
#include "keyboard-font.h"
enum { CHAR, SEND, SHIFT, CTRL, ALT, SYMBOL, FUNCTION, FUNCTION_FIRST, CALIBRATE };
struct key { int x,y,w,h,action; char label[16],text[20]; };
struct event { int32_t sec,usec; uint16_t type,code; int32_t value; };
static struct key keys[64];
static int nkeys,page,shift,ctrl,alt,held_ctrl,fb=-1,master=-1,stride=960,fb_height=240,native_rotation;
static unsigned char *pixels,tx[4096];
static size_t tx_count;
static int selected=-1,redraw=1,pixels_mapped;
static int drawn_page=-1,drawn_selected=-1,drawn_ctrl,drawn_shift,drawn_alt;
static int32_t raw_x,raw_y;
static int touch_down,previous_down;
static int calibrated,cal_step,cal_x1,cal_y1,cal_x2,cal_y2;
static int cal_pending_x,cal_pending_y;
static int calibration_valid(int x1,int y1,int x2,int y2) {
    return x1>=0 && x1<=4095 && y1>=0 && y1<=4095 &&
        x2>=0 && x2<=4095 && y2>=0 && y2<=4095 &&
        abs(x2-x1)>256 && abs(y2-y1)>256;
}
static int read_calibration(const char *path) {
    FILE *file=fopen(path,"r");
    if(!file){if(errno!=ENOENT)perror(path);return 0;}
    char text[128];size_t count=fread(text,1,sizeof(text)-1,file);
    int extra=fgetc(file),failed=ferror(file);fclose(file);
    if(failed || extra!=EOF || memchr(text,0,count))goto invalid;
    text[count]=0;char *next=text;int values[4];
    for(int i=0;i<4;i++) {
        char *end;errno=0;long value=strtol(next,&end,10);
        if(errno || end==next || value<0 || value>4095)goto invalid;
        values[i]=(int)value;next=end;
    }
    while(isspace((unsigned char)*next))next++;
    if(*next || !calibration_valid(values[0],values[1],values[2],values[3]))goto invalid;
    cal_x1=values[0];cal_y1=values[1];cal_x2=values[2];cal_y2=values[3];
    calibrated=1;return 1;
invalid:
    fprintf(stderr,"Invalid touch calibration profile: %s\n",path);return 0;
}
static void export_calibration(void) {
    const char *path="/tmp/3ds-touch-calibration.conf";
    FILE *file=fopen(path,"w");
    if(file) {
        int failed=fprintf(file,"%d %d %d %d\n",cal_x1,cal_y1,cal_x2,cal_y2)<0;
        if(fclose(file)!=0)failed=1;
        if(failed)perror(path);
    } else perror(path);
    printf("\nTOUCH_CALIBRATION: %d %d %d %d\n",cal_x1,cal_y1,cal_x2,cal_y2);
    printf("Calibration data: %s (also shown on Fn page 3)\n",path);
}

static struct termios saved_stdin;
static int restore_stdin;
static volatile sig_atomic_t child_changed;
static void child_signal(int signo) { (void)signo; child_changed=1; }
static void queue(const char *text) {
    size_t size=strlen(text);
    if(size>sizeof(tx)-tx_count) { fputs("\a",stdout); return; }
    memcpy(tx+tx_count,text,size); tx_count+=size;
}
static void send_key(const char *text) {
    int control=ctrl || held_ctrl;
    int modifiers=shift || ctrl || alt;
    char translated[48];size_t size=strlen(text);
    if(size==1) {
        unsigned char byte=text[0];
        if(shift && byte>='a' && byte<='z')byte-=32;
        if(control && ((byte>='@' && byte<='_') || (byte>='a' && byte<='z')))byte&=31;
        else if(control && byte==' ')byte=0;
        if(alt && tx_count<sizeof(tx))tx[tx_count++]=27;
        if(tx_count<sizeof(tx))tx[tx_count++]=byte;
    } else if(size>=3 && text[0]==27 && (shift || control || alt)) {
        int mod=1+shift+2*alt+4*control;
        if((text[1]=='[' || text[1]=='O') && size==3) {
            snprintf(translated,sizeof(translated),"\033[1;%d%c",mod,text[2]);queue(translated);
        } else if(text[size-1]=='~') {
            snprintf(translated,sizeof(translated),"\033[%.*s;%d~",(int)size-3,text+2,mod);queue(translated);
        } else queue(text);
    } else queue(text);
    shift=ctrl=alt=0;if(modifiers)redraw=1;
}
static void add(int x,int y,int w,int h,const char *label,const char *text,int action) {
    if(nkeys==64)return;
    struct key *k=&keys[nkeys++];
    *k=(struct key){.x=x,.y=y,.w=w,.h=h,.action=action};
    snprintf(k->label,sizeof(k->label),"%s",label);snprintf(k->text,sizeof(k->text),"%s",text);
}
static void row_chars(const char *text,int y) {
    int n=strlen(text);
    for(int i=0;i<n;i++) {
        char label[2]={text[i],0},output[2]={text[i],0};
        if(output[0]>='A' && output[0]<='Z')output[0]+=32;
        add(i*320/n,y,(i+1)*320/n-i*320/n,40,label,output,CHAR);
    }
}
static void layout(void) {
    nkeys=0;
    if(page<4) {
        add(0,0,56,28,"Esc","\033",SEND);
        add(56,0,56,28,"Tab","\t",SEND);
        add(184,0,48,28,"Del","\033[3~",SEND);
        add(232,0,88,28,"Backspace","\177",SEND);
    }
    if(page==0) {
        row_chars("QWERTYUIOP",28);row_chars("ASDFGHJKL",68);
        add(0,108,45,40,"Shift","",SHIFT);
        for(int i=0;i<7;i++) {
            char label[2]={"ZXCVBNM"[i],0},output[2]={"zxcvbnm"[i],0};
            add(45+i*28,108,28,40,label,output,CHAR);
        }
        add(241,108,79,40,"Enter","\r",SEND);
    } else if(page==1) {
        add(136,0,48,28,"ABC","",SYMBOL);
        row_chars("1234567890",28);row_chars("!@#$%^&*()",68);row_chars("-_=+[]{}\\|",108);
    } else if(page==2) {
        for(int i=0;i<12;i++) {
            char label[8],text[16];snprintf(label,sizeof(label),"F%d",i+1);
            if(i<4)snprintf(text,sizeof(text),"\033O%c",'P'+i);
            else { static const int numbers[]={15,17,18,19,20,21,23,24};snprintf(text,sizeof(text),"\033[%d~",numbers[i-4]); }
            add((i%4)*80,28+(i/4)*40,80,40,label,text,SEND);
        }
    } else if(page==3) {
        static const char *names[]={"Home","End","PgUp","PgDn","Ins","Del","Tab","Esc","^C","^D","^Z","^L"};
        static const char *texts[]={"\033[H","\033[F","\033[5~","\033[6~","\033[2~","\033[3~","\t","\033","\003","\004","\032","\014"};
        for(int i=0;i<12;i++)add((i%4)*80,28+(i/4)*40,80,40,names[i],texts[i],SEND);
    }
    if(page==5)return;
    if(page==4) {
        add(0,196,80,44,"ABC","",FUNCTION);
        add(80,196,160,44,"Calibrate","",CALIBRATE);
        add(240,196,80,44,"Fn 1","",FUNCTION_FIRST);return;
    }
    add(0,148,42,44,"Ctrl","",CTRL);add(42,148,36,44,"Alt","",ALT);
    add(78,148,192,44,"Space"," ",SEND);
    add(270,148,50,44,page>=2?"Next":"Fn","",FUNCTION);
    if(page==1) {
        const char *extra[]={";",":","'","\"","<",">",",",".","/","?","\140","~"};
        for(int i=0;i<12;i++)add(i*320/12,192,(i+1)*320/12-i*320/12,48,extra[i],extra[i],CHAR);
    } else {
        add(0,192,64,48,"Sym","",SYMBOL);
        const char *punctuation[]={".","/","-","_"};
        for(int i=0;i<4;i++)add(64+i*64,192,64,48,punctuation[i],punctuation[i],CHAR);
    }
}
static void pixel(int x,int y) {
    if((unsigned)x>=320 || (unsigned)y>=240)return;
    unsigned char *p=pixels+(native_rotation ? x*stride+(239-y)*3 : y*stride+x*3);p[0]=p[1]=p[2]=255;
}
static void label(int x,int y,const char *text) {
    for(size_t i=0;text[i];i++) {
        unsigned char ch=text[i];if(ch<32 || ch>126)ch='?';
        for(int dy=0;dy<16;dy++)for(int dx=0;dx<8;dx++)
            if(font[ch-32][dy]&(1<<dx))pixel(x+i*8+dx,y+dy);
    }
}
static void outline(const struct key *k,int margin) {
    int left=k->x+margin,right=k->x+k->w-margin-1,top=k->y+margin,bottom=k->y+k->h-margin-1;
    for(int x=left;x<=right;x++){pixel(x,top);pixel(x,bottom);}
    for(int y=top;y<=bottom;y++){pixel(left,y);pixel(right,y);}
}
static void clear_rect(int x,int y,int w,int h) {
    if(x<0 || y<0 || w<0 || h<0 || x+w>320 || y+h>240)return;
    if(native_rotation) {
        for(int column=x;column<x+w;column++)
            memset(pixels+column*stride+(240-y-h)*3,0,(size_t)h*3);
    } else {
        for(int row=y;row<y+h;row++)memset(pixels+row*stride+x*3,0,(size_t)w*3);
    }
}
static int key_active(int index,int selection,int control,int shifted,int alternate) {
    const struct key *k=&keys[index];
    return index==selection || (k->action==CTRL && control) ||
        (k->action==SHIFT && shifted) || (k->action==ALT && alternate);
}
static void draw_key(int index) {
    const struct key *k=&keys[index];clear_rect(k->x,k->y,k->w,k->h);outline(k,1);
    if(key_active(index,selected,ctrl,shift,alt))outline(k,3);
    label(k->x+(k->w-(int)strlen(k->label)*8)/2,k->y+(k->h-16)/2,k->label);
}
static void draw(void) {
    int full=drawn_page!=page || page==5 || !pixels_mapped;
    int modifiers=drawn_ctrl!=(ctrl || held_ctrl) || drawn_shift!=shift || drawn_alt!=alt;
    if(full) {layout();memset(pixels,0,(size_t)stride*fb_height);}
    if(full || modifiers) {
        if(page!=1) {
            clear_rect(page<4?112:0,0,page<4?72:320,page<4?28:20);
            const char *title=page==0?"ABC":page==2?"FN1":page==3?"FN2":page==4?"FN 3/3: BUTTONS":"TOUCH CALIBRATION";
            label((320-(int)strlen(title)*8)/2,page<4?6:2,title);
        }
    }
    if(full && page==4) {
        const char *help[]={"A / Start : Enter","B : Backspace","D-pad : Arrow keys","L : Ctrl (hold)","R : Tab","Y : Mouse left (GUI)","X : Mouse right (GUI)","Select : Keyboard pages"};
        for(int i=0;i<8;i++)label(8,22+i*20,help[i]);
        char data[40];
        if(calibrated)snprintf(data,sizeof(data),"CAL %d %d %d %d",cal_x1,cal_y1,cal_x2,cal_y2);
        else snprintf(data,sizeof(data),"CAL: not set");
        label(8,178,data);
    }
    if(page==5) {
        label(40,90,"Tap the cross, then release");
        label(40,110,"B cancels calibration");
        int x=cal_step?296:24,y=cal_step?200:40;
        for(int offset=-12;offset<=12;offset++){pixel(x+offset,y);pixel(x,y+offset);}
    }
    for(int i=0;i<nkeys;i++)
        if(full || key_active(i,selected,ctrl || held_ctrl,shift,alt)!=
                   key_active(i,drawn_selected,drawn_ctrl,drawn_shift,drawn_alt))draw_key(i);
    if(fb>=0 && !pixels_mapped) {
        size_t total=(size_t)stride*fb_height,offset=0;
        while(offset<total) {
            ssize_t count=pwrite(fb,pixels+offset,total-offset,offset);
            if(count<0 && errno==EINTR)continue;
            if(count<=0){perror("write fb1");break;}offset+=count;
        }
    }
    drawn_page=page;drawn_selected=selected;
    drawn_ctrl=ctrl || held_ctrl;drawn_shift=shift;drawn_alt=alt;redraw=0;
}
static void press(int index) {
    if(index<0 || index>=nkeys)return;
    const struct key *k=&keys[index];
    switch(k->action) {
        case SHIFT:shift=!shift;break;case CTRL:ctrl=!ctrl;break;case ALT:alt=!alt;break;
        case SYMBOL:page=page==1?0:1;break;
        case CALIBRATE:page=5;cal_step=0;break;
        case FUNCTION_FIRST:page=2;break;
        case FUNCTION:page=page<2?2:page==4?0:page+1;break;
        default:send_key(k->text);break;
    }
    redraw=1;
}
static void button(unsigned code) {
    if(page==5 && code==305){page=4;redraw=1;return;}
    switch(code) {
        case 304:case 315:send_key("\r");break;case 305:send_key("\177");break;
        case 311:send_key("\t");break;
        case 103:send_key("\033[A");break;case 108:send_key("\033[B");break;
        case 105:send_key("\033[D");break;case 106:send_key("\033[C");break;
        case 314:page=page<2?2:page==4?0:page+1;redraw=1;break;
    }
}
/* Keep pointer traffic off the PTY. Only the frontend reads evdev.
 * Datagram v1: version, signed relative dx/dy, held left/right mask. */
static int pad_x, pad_y, pointer_fd = -1;
static unsigned char buttons, delivered;
static uint64_t next_motion;

static int velocity(int value) {
    if (value < -2048 || value > 2048) return 0;
    int n = abs(value) - 240;
    if (n <= 0) return 0;
    int step = 1 + n * n / 170000;
    if (step > 7) step = 7;
    return value < 0 ? -step : step;
}

static void pointer_tick(void) {
    int dx = velocity(pad_x), dy = velocity(pad_y);
    if (!dx && !dy && buttons == delivered) return;
    struct timespec ts;
    if (clock_gettime(CLOCK_MONOTONIC, &ts) != 0) return;
    uint64_t now = (uint64_t)ts.tv_sec * 1000 + ts.tv_nsec / 1000000;
    if (now < next_motion) {
        if (buttons == delivered) return;
        dx = dy = 0;
    } else next_motion = now + 16;
    if (pointer_fd < 0)
        pointer_fd = socket(AF_UNIX, SOCK_DGRAM | SOCK_NONBLOCK | SOCK_CLOEXEC, 0);
    if (pointer_fd < 0) return;
    const struct sockaddr_un addr = {
        .sun_family = AF_UNIX, .sun_path = "/tmp/weston-runtime/pointer"
    };
    unsigned char packet[4] = {1, (unsigned char)dx, (unsigned char)dy, buttons};
    if (sendto(pointer_fd, packet, sizeof(packet), MSG_DONTWAIT | MSG_NOSIGNAL,
               (const struct sockaddr *)&addr, sizeof(addr)) == sizeof(packet))
        delivered = buttons;
}

static void input_event(const struct event *e) {
    if (e->type == 3 && e->code == 3) pad_x = e->value;
    if (e->type == 3 && e->code == 4) pad_y = e->value;
    if (e->type == 1 && (e->code == 307 || e->code == 308)) {
        unsigned mask = e->code == 308 ? 1 : 2; /* Y left, X right */
        if (e->value) buttons |= mask;
        else buttons &= ~mask;
    }
    if(e->type==3 && e->code==0)raw_x=e->value;
    if(e->type==3 && e->code==1)raw_y=e->value;
    if(e->type==1 && e->code==330)touch_down=e->value!=0;
    else if(e->type==1 && e->code==310) {
        held_ctrl=e->value!=0;redraw=1;
    } else if(e->type==1 && e->value==1)button(e->code);
    if(e->type==0 && e->code==0) {
        pointer_tick();
        if(page==5) {
            if(touch_down && !previous_down) {
                if(!cal_step) {
                    if(raw_x>=0 && raw_x<=4095 && raw_y>=0 && raw_y<=4095) {
                        cal_pending_x=raw_x;cal_pending_y=raw_y;cal_step=1;
                    }
                } else if(calibration_valid(cal_pending_x,cal_pending_y,raw_x,raw_y)) {
                    cal_x1=cal_pending_x;cal_y1=cal_pending_y;cal_x2=raw_x;cal_y2=raw_y;
                    calibrated=1;page=4;export_calibration();
                } else cal_step=0;
                redraw=1;
            }
            previous_down=touch_down;return;
        }
        int x=calibrated?24+(raw_x-cal_x1)*272/(cal_x2-cal_x1):raw_x*320/4096;
        int y=calibrated?40+(raw_y-cal_y1)*160/(cal_y2-cal_y1):raw_y*240/4096,hit=-1;
        for(int i=0;i<nkeys;i++) {
            const struct key *k=&keys[i];
            if(x>=k->x && x<k->x+k->w && y>=k->y && y<k->y+k->h){hit=i;break;}
        }
        if(touch_down && !previous_down){selected=hit;press(hit);}
        if(!touch_down && previous_down){selected=-1;redraw=1;}
        previous_down=touch_down;
    }
}
static void cleanup(void){if(restore_stdin)tcsetattr(0,TCSANOW,&saved_stdin);}
static void prepare_fb(void) {
    fb=open("/dev/fb1",O_RDWR|O_CLOEXEC);
    if(fb<0){perror("bottom /dev/fb1 unavailable");return;}
    uint32_t variable[64]={0},fixed[32]={0};
    if(ioctl(fb,0x4600,variable)<0 || ioctl(fb,0x4602,fixed)<0 || variable[6]!=24 ||
        !((variable[0]==320 && variable[1]==240 && variable[34]==0) ||
          (variable[0]==240 && variable[1]==320 && variable[34]==1)) ||
        fixed[11]<variable[0]*3 || fixed[11]>4096) {
        fputs("Unsupported bottom framebuffer geometry\n",stderr);close(fb);fb=-1;return;
    }
    stride=fixed[11];fb_height=variable[1];native_rotation=variable[34]==1;
}
static int timer_services(unsigned long long *count) {
    FILE *f=fopen("/proc/interrupts","r");
    if(!f){perror("open interrupts");return -1;}
    int valid=fscanf(f,"0: %llu",count)==1;fclose(f);
    if(!valid){fputs("Cannot parse timer service count\n",stderr);return -1;}
    return 0;
}
struct task_sample { int valid; char state; unsigned long long user,system; };
static struct task_sample sample_task(pid_t pid) {
    struct task_sample out={0};char path[64],line[512];
    snprintf(path,sizeof(path),"/proc/%ld/stat",(long)pid);
    FILE *f=fopen(path,"r");if(!f)return out;
    char *read=fgets(line,sizeof(line),f);fclose(f);if(!read)return out;
    char *end=strrchr(line,')');if(!end)return out;
    char *saved=NULL,*token=strtok_r(end+1," \t\n",&saved);
    for(int field=3;token && field<=15;field++,token=strtok_r(NULL," \t\n",&saved)) {
        if(field==3)out.state=token[0];
        if(field==14)out.user=strtoull(token,NULL,10);
        if(field==15){out.system=strtoull(token,NULL,10);out.valid=1;}
    }
    return out;
}
static int irq_rate(void) {
    unsigned long long before,after;
    pid_t ids[3]={1,getppid(),getpid()};struct task_sample tasks[3];
    for(int i=0;i<3;i++)tasks[i]=sample_task(ids[i]);
    struct timespec start,end,remaining={.tv_sec=2};
    if(clock_gettime(CLOCK_MONOTONIC,&start)<0 || timer_services(&before)<0)return 1;
    while(nanosleep(&remaining,&remaining)<0)
        if(errno!=EINTR){perror("activity sleep");return 1;}
    if(timer_services(&after)<0 || clock_gettime(CLOCK_MONOTONIC,&end)<0)return 1;
    long long ns=(long long)(end.tv_sec-start.tv_sec)*1000000000+end.tv_nsec-start.tv_nsec;
    if(ns<=0 || after<before){fputs("Invalid activity counter interval\n",stderr);return 1;}
    printf("Timer service count: %llu -> %llu\n",before,after);
    printf("Measured interval: %lld ms, rate: %llu /s\n",ns/1000000,
           (after-before)*1000000000ULL/(unsigned long long)ns);
    for(int i=0;i<3;i++) {
        struct task_sample next=sample_task(ids[i]);
        if(tasks[i].valid && next.valid && next.user>=tasks[i].user && next.system>=tasks[i].system)
            printf("PID %ld state %c->%c charged user %llu ms system %llu ms\n",
                (long)ids[i],tasks[i].state,next.state,
                (next.user-tasks[i].user)*10,(next.system-tasks[i].system)*10);
        else printf("PID %ld accounting unavailable\n",(long)ids[i]);
    }
    return 0;
}
int main(int argc,char **argv) {
    if(argc==3 && !strcmp(argv[1],"--check-touch-calibration")) {
        if(!read_calibration(argv[2])) {
            fputs("Invalid or unreadable touch calibration\n",stderr);return 1;
        }
        printf("%d %d %d %d\n",cal_x1,cal_y1,cal_x2,cal_y2);return 0;
    }
    if(argc==2 && !strcmp(argv[1],"--irq-rate"))return irq_rate();
    if(argc>=2 && !strcmp(argv[1],"--preview")) {
        if(argc==3)page=atoi(argv[2]);
        pixels=calloc(stride,240);if(!pixels)return 1;
        draw();printf("P6\n320 240\n255\n");fwrite(pixels,1,(size_t)stride*240,stdout);free(pixels);return 0;
    }
    setvbuf(stdout,NULL,_IONBF,0);
    setenv("PATH","/bin:/usr/bin",1);setenv("HOME","/root",1);setenv("SHELL","/bin/bash",1);
    setenv("TERM","vt100",1);setenv("LANG","C",1);setenv("LC_ALL","C",1);if(chdir("/root")<0)perror("HOME");
    const char *profiles[]={"/tmp/3ds-touch-calibration.conf",
        "/etc/3ds-touch-calibration.conf","/root/.touch-calibration"};
    for(size_t i=0;i<sizeof(profiles)/sizeof(profiles[0]);i++) {
        if(read_calibration(profiles[i])) {
            printf("Touch calibration loaded: %s\n",profiles[i]);export_calibration();break;
        }
    }
    struct timespec screen_start,screen_end;
    int timed=clock_gettime(CLOCK_MONOTONIC,&screen_start)==0;
    prepare_fb();
    if(fb>=0 && native_rotation) {
        pixels=mmap(NULL,(size_t)stride*fb_height,PROT_READ|PROT_WRITE,MAP_SHARED,fb,0);
        if(pixels!=MAP_FAILED)pixels_mapped=1;
        else {pixels=NULL;perror("framebuffer mmap; using write fallback");}
    }
    if(!pixels)pixels=calloc(stride,fb_height);
    if(!pixels){perror("keyboard pixels");return 1;}draw();
    if(timed && clock_gettime(CLOCK_MONOTONIC,&screen_end)==0)
        printf("Keyboard ready: first frame %lld ms\n",
            (long long)(screen_end.tv_sec-screen_start.tv_sec)*1000+
            (screen_end.tv_nsec-screen_start.tv_nsec)/1000000);

    master=posix_openpt(O_RDWR|O_NOCTTY|O_NONBLOCK|O_CLOEXEC);
    if(master<0 || grantpt(master)<0 || unlockpt(master)<0){perror("PTY");return 1;}
    char *name=ptsname(master);if(!name){perror("ptsname");return 1;}
    char slave_name[80];snprintf(slave_name,sizeof(slave_name),"%s",name);
    struct winsize size={.ws_row=30,.ws_col=66,.ws_xpixel=400,.ws_ypixel=240};ioctl(master,TIOCSWINSZ,&size);
    signal(SIGCHLD,child_signal);
    pid_t child=fork();if(child<0){perror("terminal fork");return 1;}
    if(!child) {
        close(master);if(fb>=0)close(fb);if(setsid()<0){perror("setsid");_exit(1);}
        int slave=open(slave_name,O_RDWR);
        if(slave<0 || ioctl(slave,TIOCSCTTY,0)<0){perror("controlling PTY");_exit(1);}
        for(int i=0;i<3;i++)if(dup2(slave,i)<0)_exit(1);
        if(slave>2)close(slave);
        execl("/bin/bash","bash","--noprofile","-i",(char *)0);perror("exec Bash");_exit(1);
    }
    int inputs[16],count=0;
    for(int i=0;i<16;i++) {
        char path[64];snprintf(path,sizeof(path),"/dev/input/event%d",i);
        int fd=open(path,O_RDONLY|O_NONBLOCK|O_CLOEXEC);if(fd>=0)inputs[count++]=fd;
    }
    if(tcgetattr(0,&saved_stdin)==0) {
        struct termios raw=saved_stdin;cfmakeraw(&raw);restore_stdin=tcsetattr(0,TCSANOW,&raw)==0;atexit(cleanup);
    }
    fputs("\nStarryOS ARM32 terminal: original PTY + Bash\n",stdout);
    if(!count)fputs("No input device; serial input only.\n",stdout);
    for(;;) {
        struct pollfd fds[18]={{.fd=master,.events=POLLIN|(tx_count?POLLOUT:0)},{.fd=0,.events=restore_stdin?POLLIN:0}};
        for(int i=0;i<count;i++)fds[i+2]=(struct pollfd){.fd=inputs[i],.events=POLLIN};
        int ready=poll(fds,(nfds_t)count+2,16);
        if(ready<0 && errno!=EINTR){perror("terminal poll");break;}
        for(int i=0;i<count;i++) {
            if(!(fds[i+2].revents&POLLIN))continue;
            /* Bound each pass, but drain bursts instead of adding a timed
             * poll interval for every 32 queued hardware events. */
            for(int batch=0;batch<16;batch++) {
                struct event events[32];ssize_t bytes=read(inputs[i],events,sizeof(events));
                if(bytes<0 && errno==EINTR){batch--;continue;}
                if(bytes<=0)break;
                for(size_t j=0;j<(size_t)bytes/sizeof(events[0]);j++)input_event(&events[j]);
            }
        }
        pointer_tick();
        if(fds[1].revents&POLLIN) {
            char input[128];ssize_t bytes=read(0,input,sizeof(input));
            if(bytes>0 && (size_t)bytes<=sizeof(tx)-tx_count){memcpy(tx+tx_count,input,bytes);tx_count+=bytes;}
        }
        if(tx_count) {
            ssize_t bytes=write(master,tx,tx_count);
            if(bytes>0){memmove(tx,tx+bytes,tx_count-bytes);tx_count-=bytes;}
            else if(bytes<0 && errno!=EAGAIN && errno!=EINTR){perror("PTY write");break;}
        }
        for(int batch=0;batch<16;batch++) {
            char buffer[2048];ssize_t bytes=read(master,buffer,sizeof(buffer));if(bytes<=0)break;
            size_t offset=0;
            while(offset<(size_t)bytes) {
                ssize_t written=write(1,buffer+offset,bytes-offset);
                if(written<0 && errno==EINTR)continue;
                if(written<=0)break;
                offset+=written;
            }
        }
        if(redraw)draw();
        if(child_changed) {
            child_changed=0;int status,done=0;pid_t reaped;
            while((reaped=waitpid(-1,&status,WNOHANG))>0)
                if(reaped==child){printf("\nShell exited (%d).\n",status);done=1;}
            if(done)break;
        }
    }
    cleanup();
    if(getpid()==1)for(;;){int status;if(wait(&status)<0)sleep(1);}
    return 0;
}
