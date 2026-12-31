#!/bin/bash
# Interactive TUI Control Panel for Nintendo Old 3DS StarryOS.
# Uses standard Linux /sys/class/{leds,power_supply,backlight} interfaces.

LED_DIR="/sys/class/leds/3ds:notification"
BAT_DIR="/sys/class/power_supply/3ds-battery"
TOP_BL="/sys/class/backlight/3ds-top"
BOT_BL="/sys/class/backlight/3ds-bottom"

read_val() {
    local f="$1" def="$2" v
    if [[ -r "$f" ]]; then
        IFS= read -r v < "$f" 2>/dev/null && printf '%s' "$v" && return
    fi
    printf '%s' "$def"
}

clamp() {
    local v="$1" lo="$2" hi="$3"
    (( v < lo )) && v=$lo
    (( v > hi )) && v=$hi
    printf '%d' "$v"
}

bar() {
    local v="$1" max="$2" width=18 filled i out=""
    (( max <= 0 )) && max=1
    filled=$(( (v * width + max / 2) / max ))
    (( filled > width )) && filled=$width
    (( filled < 0 )) && filled=0
    for (( i = 0; i < width; i++ )); do
        if (( i < filled )); then out+="#"; else out+="-"; fi
    done
    printf '[%s]' "$out"
}

load_state() {
    LED_OK=0
    if [[ -d "$LED_DIR" ]]; then
        LED_OK=1
        LED_BRI=$(read_val "$LED_DIR/brightness" 255)
        read -r LED_R LED_G LED_B <<< "$(read_val "$LED_DIR/multi_intensity" "0 0 0")"
    else
        LED_BRI=0; LED_R=0; LED_G=0; LED_B=0
    fi

    BL_OK=0
    if [[ -d "$TOP_BL" && -d "$BOT_BL" ]]; then
        BL_OK=1
        BL_MAX=$(read_val "$TOP_BL/max_brightness" 172)
        BL_TOP=$(read_val "$TOP_BL/brightness" 0)
        BL_BOT=$(read_val "$BOT_BL/brightness" 0)
    else
        BL_MAX=172; BL_TOP=0; BL_BOT=0
    fi

    BAT_OK=0
    if [[ -d "$BAT_DIR" ]]; then
        BAT_OK=1
        BAT_CAP=$(read_val "$BAT_DIR/capacity" "0")
        BAT_STS=$(read_val "$BAT_DIR/status" "Unknown")
        BAT_UV=$(read_val "$BAT_DIR/voltage_now" "0")
        BAT_TEMP=$(read_val "$BAT_DIR/temp" "0")
        BAT_ON=$(read_val "$BAT_DIR/online" "0")
    fi
}

apply_led() {
    (( LED_OK )) || return
    printf '%d %d %d\n' "$LED_R" "$LED_G" "$LED_B" > "$LED_DIR/multi_intensity" 2>/dev/null
    printf '%d\n' "$LED_BRI" > "$LED_DIR/brightness" 2>/dev/null
}

apply_bl() {
    (( BL_OK )) || return
    printf '%d\n' "$BL_TOP" > "$TOP_BL/brightness" 2>/dev/null
    printf '%d\n' "$BL_BOT" > "$BOT_BL/brightness" 2>/dev/null
}

draw() {
    local now bat_line v_mv v_int v_dec t_int t_dec ac_str
    now=$(date '+%Y-%m-%d %H:%M:%S' 2>/dev/null || echo 'N/A')
    printf '\033[H\033[2J'
    printf '\033[1;36m================ 3DS Control Panel ================\033[0m\n'
    printf ' RTC Clock : \033[1m%s\033[0m\n' "$now"
    if (( BAT_OK )); then
        v_mv=$(( BAT_UV / 1000 ))
        v_int=$(( v_mv / 1000 ))
        v_dec=$(( (v_mv % 1000) / 10 ))
        t_int=$(( BAT_TEMP / 10 ))
        t_dec=$(( BAT_TEMP % 10 ))
        (( t_dec < 0 )) && t_dec=$(( -t_dec ))
        if [[ "$BAT_ON" == "1" ]]; then ac_str="AC:ON"; else ac_str="AC:OFF"; fi
        printf ' Battery   : \033[1;32m%3d%%\033[0m %s %s\n' "$BAT_CAP" "$(bar "$BAT_CAP" 100)" "$BAT_STS"
        printf ' Power     : %d.%02dV  Temp: %d.%dC  (%s)\n' "$v_int" "$v_dec" "$t_int" "$t_dec" "$ac_str"
    else
        printf ' Battery   : \033[33mN/A (no 3DS MCU)\033[0m\n'
    fi
    printf '\033[36m---------------------------------------------------\033[0m\n'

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
    local i prefix
    for (( i = 0; i < 6; i++ )); do
        if (( i == SEL )); then
            prefix='\033[1;33m> '
        else
            prefix='  '
        fi
        printf "${prefix}%s %s %3d/%-3d\033[0m\n" "${labels[$i]}" "$(bar "${vals[$i]}" "${maxs[$i]}")" "${vals[$i]}" "${maxs[$i]}"
    done

    printf '\033[36m---------------------------------------------------\033[0m\n'
    printf ' LED Presets: [0]Off [1]Red [2]Grn [3]Blu\n'
    printf '              [4]Cyn [5]Pur [6]Yel [7]Wht\n'
    printf ' Keys: Up/Down=Select  Left/Right=Adjust\n'
    printf '       [r]=Refresh  [q]=Quit\n'
}

cleanup() {
    printf '\033[?25h\033[0m\n'
    stty "$OLD_STTY" 2>/dev/null || true
}

OLD_STTY=$(stty -g 2>/dev/null || true)
trap cleanup EXIT INT TERM
stty -echo -icanon min 1 time 0 2>/dev/null || true
printf '\033[?25l'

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
                0) LED_R=$(clamp $(( LED_R + delta )) 0 255); apply_led ;;
                1) LED_G=$(clamp $(( LED_G + delta )) 0 255); apply_led ;;
                2) LED_B=$(clamp $(( LED_B + delta )) 0 255); apply_led ;;
                3) LED_BRI=$(clamp $(( LED_BRI + delta )) 0 255); apply_led ;;
                4) (( delta = delta > 0 ? 12 : -12 )); BL_TOP=$(clamp $(( BL_TOP + delta )) 0 "$BL_MAX"); apply_bl ;;
                5) (( delta = delta > 0 ? 12 : -12 )); BL_BOT=$(clamp $(( BL_BOT + delta )) 0 "$BL_MAX"); apply_bl ;;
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
