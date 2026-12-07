prefill good morning
prefill run
prefill see you tomorrow
prefill bread
prefill market
prefill coffee
prefill library
prefill "كيف حالك اليوم؟"
prefill "شكرا جزيلا"
prefill "The market wakes up before the sun does."
prefill "Nobody here is in a hurry, and somehow everything still gets done on time."
prefill "مرحبا بكم في مكتبة المدينة"
for id in 2 4 6 9; do demo_env "$POCK_BIN" history star "$id" >/dev/null; done
spawn demo_env "$POCK_BIN" archive
wait_for 200 xdotool search --onlyvisible --class pock
sleep 1.2
xdotool mousemove 1900 1060
clip_start archive
pause 900
tap j
pause 500
tap j
pause 500
tap j
pause 700
tap slash
pause 300
typed "mor"
pause 1600
tap BackSpace BackSpace BackSpace
pause 400
tap Return
pause 700
tap S
pause 1600
tap v
pause 1500
tap space
pause 2400
tap 3
pause 1200
tap space
pause 2000
tap 4
pause 1200
tap Escape
pause 700
tap S
pause 500
tap g
pause 1200
POSTER_AT=10.8
clip_stop archive 468 204 984 664
