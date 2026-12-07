demo_env "$POCK_BIN" select on >/dev/null
browser article.html
xdotool mousemove 420 700
pause 400
clip_start select
pause 700
glide 1008 413 900
press
glide 131 413 1100
release
pause 2600
glide 420 700 700
click
pause 900
glide 950 480 800
clicks 3
pause 2600
glide 420 700 700
click
pause 900
POSTER_AT=3.6
clip_stop select 90 24 1440 810
