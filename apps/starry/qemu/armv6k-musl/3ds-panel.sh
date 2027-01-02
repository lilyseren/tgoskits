#!/bin/bash
# Interactive TUI Control Panel for Nintendo Old 3DS StarryOS.
# Zero-fork redraw loop using standard Linux /sys/class/{leds,power_supply,backlight}.

LED_DIR="/sys/class/leds/3ds:notification"
BAT_DIR="/sys/class/power_supply/3ds-battery"
TOP_BL="/sys/class/backlight/3ds-top"
BOT_BL="/sys/class/backlight/3ds-bottom"

BAR_FULL="##################"
BAR_EMPTY="------------------"
BAR_W=18

read_var() {
    local __out="$1" f="$2" def="$3" v=""
    if [[ -r "$f" ]] && IFS= read -r v < "$f" 2>/dev/null; then
        printf -v "$__out" '%s' "$v"
    else
        printf -v "$__out" '%s' "$def"
    fi
}

make_bar() {
    local v="$1" max="$2" filled empty
    (( max <= 0 )) && max=1
    filled=$(( (v * BAR_W + max / 2) / max ))
    (( filled > BAR_W )) && filled=$BAR_W
    (( filled < 0 )) && filled=0
    empty=$(( BAR_W - filled ))
    BAR="[${BAR_FULL:0:filled}${BAR_EMPTY:0:empty}]"
}

load_state() {
    local rgb=""
    LED_OK=0
    if [[ -d "$LED_DIR" ]]; then
        LED_OK=1
        read_var LED_BRI "$LED_DIR/brightness" 255
        read_var rgb "$LED_DIR/multi_intensity" "0 0 0"
        read -r LED_R LED_G LED_B <<< "$rgb"
    else
        LED_BRI=0; LED_R=0; LED_G=0; LED_B=0
    fi

    BL_OK=0
    if [[ -d "$TOP_BL" && -d "$BOT_BL" ]]; then
        BL_OK=1
        read_var BL_MAX "$TOP_BL/max_brightness" 172
        read_var BL_TOP "$TOP_BL/brightness" 0
        read_var BL_BOT "$BOT_BL/brightness" 0
    else
        BL_MAX=172; BL_TOP=0; BL_BOT=0
    fi

    BAT_OK=0
    if [[ -d "$BAT_DIR" ]]; then
        BAT_OK=1
        read_var BAT_CAP "$BAT_DIR/capacity" "0"
        read_var BAT_STS "$BAT_DIR/status" "Unknown"
        read_var BAT_UV "$BAT_DIR/voltage_now" "0"
        read_var BAT_TEMP "$BAT_DIR/temp" "0"
        read_var BAT_ON "$BAT_DIR/online" "0"
    fi
}

apply_led() {
    (( LED_OK )) || return
    printf '%d %d %d\n' "$LED_R" "$LED_G" "$LED_B" > "$LED_DIR/multi_intensity" 2>/dev/null
    printf '%d\n' "$LED_BRI" > "$LED_DIR/brightness" 2>/dev/null
}

apply_bl_top() {
    (( BL_OK )) || return
    printf '%d\n' "$BL_TOP" > "$TOP_BL/brightness" 2>/dev/null
}

apply_bl_bot() {
    (( BL_OK )) || return
    printf '%d\n' "$BL_BOT" > "$BOT_BL/brightness" 2>/dev/null
}

draw() {
    local now line frame="" v_mv v_int v_dec t_int t_dec ac_str i prefix
    printf -v now '%(%Y-%m-%d %H:%M:%S)T' -1

    printf -v frame '\033[H\033[1;36m================ 3DS Control Panel ================\033[0m\033[K\n'
    printf -v line ' RTC Clock : \033[1m%s\033[0m\033[K\n' "$now"
    frame+="$line"

    if (( BAT_OK )); then
        v_mv=$(( BAT_UV / 1000 ))
        v_int=$(( v_mv / 1000 ))
        v_dec=$(( (v_mv % 1000) / 10 ))
        t_int=$(( BAT_TEMP / 10 ))
        t_dec=$(( BAT_TEMP % 10 ))
        (( t_dec < 0 )) && t_dec=$(( -t_dec ))
        if [[ "$BAT_ON" == "1" ]]; then ac_str="AC:ON"; else ac_str="AC:OFF"; fi
        make_bar "$BAT_CAP" 100
        printf -v line ' Battery   : \033[1;32m%3d%%\033[0m %s %s\033[K\n' "$BAT_CAP" "$BAR" "$BAT_STS"
        frame+="$line"
        printf -v line ' Power     : %d.%02dV  Temp: %d.%dC  (%s)\033[K\n' "$v_int" "$v_dec" "$t_int" "$t_dec" "$ac_str"
        frame+="$line"
    else
        printf -v line ' Battery   : \033[33mN/A (no 3DS MCU)\033[0m\033[K\n'
        frame+="$line"
    fi

    frame+=$'\033[36m---------------------------------------------------\033[0m\033[K\n'

    local labels=(
        "LED Red         "
        "LED Green       "
        "LED Blue        "
        "LED Brightness  "
        "Top Backlight   "
        "Bottom Backlight"
    )
    local vals=("$LED_R" "$LED_G" "$LED_B" "$LED_BRI" "$BL_TOP" "$BL_BOT")
    local maxs=(255 255 255 255 "$BL_MAX" "$BL_MAX")
    for (( i = 0; i < 6; i++ )); do
        if (( i == SEL )); then
            prefix=$'\033[1;33m> '
        else
            prefix='  '
        fi
        make_bar "${vals[$i]}" "${maxs[$i]}"
        printf -v line '%s%s %s %3d/%-3d\033[0m\033[K\n' "$prefix" "${labels[$i]}" "$BAR" "${vals[$i]}" "${maxs[$i]}"
        frame+="$line"
    done

    frame+=$'\033[36m---------------------------------------------------\033[0m\033[K\n'
    frame+=$' LED Presets: [0]Off [1]Red [2]Grn [3]Blu\033[K\n'
    frame+=$'              [4]Cyn [5]Pur [6]Yel [7]Wht\033[K\n'
    frame+=$' Keys: Up/Down=Select  Left/Right=Adjust\033[K\n'
    frame+=$'       [r]=Refresh  [q]=Quit\033[K\n'

    printf '%s' "$frame"
}

cleanup() {
    printf '\033[?25h\033[0m\n'
    stty "$OLD_STTY" 2>/dev/null || true
}

OLD_STTY=$(stty -g 2>/dev/null || true)
trap cleanup EXIT INT TERM
stty -echo -icanon min 1 time 0 2>/dev/null || true
printf '\033[2J\033[?25l'

SEL=0
load_state
draw

while true; do
    IFS= read -rsn1 key || break
    if [[ "$key" == $'\x1b' ]]; then
        IFS= read -rsn2 -t 0.1 rest || rest=""
        case "$rest" in
            '[A') key='UP' ;;
            '[B') key='DOWN' ;;
            '[C') key='RIGHT' ;;
            '[D') key='LEFT' ;;
        esac
    fi
    case "$key" in
        UP|w|W|k|K)
            SEL=$(( (SEL + 5) % 6 ))
            ;;
        DOWN|s|S|j|J)
            SEL=$(( (SEL + 1) % 6 ))
            ;;
        LEFT|a|A|h|H|RIGHT|d|D|l|L)
            delta=16
            [[ "$key" == LEFT || "$key" == a || "$key" == A || "$key" == h || "$key" == H ]] && delta=-16
            case "$SEL" in
                0) (( LED_R += delta )); (( LED_R < 0 )) && LED_R=0; (( LED_R > 255 )) && LED_R=255; apply_led ;;
                1) (( LED_G += delta )); (( LED_G < 0 )) && LED_G=0; (( LED_G > 255 )) && LED_G=255; apply_led ;;
                2) (( LED_B += delta )); (( LED_B < 0 )) && LED_B=0; (( LED_B > 255 )) && LED_B=255; apply_led ;;
                3) (( LED_BRI += delta )); (( LED_BRI < 0 )) && LED_BRI=0; (( LED_BRI > 255 )) && LED_BRI=255; apply_led ;;
                4) (( delta = delta > 0 ? 12 : -12 )); (( BL_TOP += delta )); (( BL_TOP < 0 )) && BL_TOP=0; (( BL_TOP > BL_MAX )) && BL_TOP=$BL_MAX; apply_bl_top ;;
                5) (( delta = delta > 0 ? 12 : -12 )); (( BL_BOT += delta )); (( BL_BOT < 0 )) && BL_BOT=0; (( BL_BOT > BL_MAX )) && BL_BOT=$BL_MAX; apply_bl_bot ;;
            esac
            ;;
        0) LED_R=0;   LED_G=0;   LED_B=0;   apply_led ;;
        1) LED_R=255; LED_G=0;   LED_B=0;   apply_led ;;
        2) LED_R=0;   LED_G=255; LED_B=0;   apply_led ;;
        3) LED_R=0;   LED_G=0;   LED_B=255; apply_led ;;
        4) LED_R=0;   LED_G=255; LED_B=255; apply_led ;;
        5) LED_R=255; LED_G=0;   LED_B=255; apply_led ;;
        6) LED_R=255; LED_G=200; LED_B=0;   apply_led ;;
        7) LED_R=255; LED_G=255; LED_B=255; apply_led ;;
        r|R) load_state ;;
        q|Q) break ;;
    esac
    draw
done
