prefill good morning
prefill run
prefill see you tomorrow
prefill "كيف حالك اليوم؟"
term 0 24 1920 1056 16
xdotool mousemove 1900 1060
clip_start history
pause 600
typed "pock history"
tap Return
pause 2000
typed "pock history --search morning"
tap Return
pause 1800
typed "pock history --csv | head -3"
tap Return
pause 2600
typed clear
tap Return
pause 700
POSTER_AT=10.8
clip_stop history 0 0 1120 630
