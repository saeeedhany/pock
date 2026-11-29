term 0 24 1920 1056 18
clip_start cli
pause 600
typed "pock translate good morning"
tap Return
pause 1500
typed 'echo "see you tomorrow" | pock translate'
tap Return
pause 1600
typed "pock translate --json run | head -14"
tap Return
pause 3000
typed clear
tap Return
pause 700
clip_stop cli 0 24 1280 720
