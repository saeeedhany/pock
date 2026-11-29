term 0 24 1920 1056 16
xdotool mousemove 1900 1060
clip_start cli
pause 600
typed "pock translate good morning"
tap Return
pause 1500
typed 'echo "see you tomorrow" | pock translate'
tap Return
pause 1600
typed "pock translate --json run | jq -r '.dictionary[0].entries[:5][].word'"
tap Return
pause 3000
typed clear
tap Return
pause 700
POSTER_AT=14.4
clip_stop cli 0 0 1120 630
