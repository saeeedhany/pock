ST_SIZE=20
text_file notes.txt "The market wakes up before the sun does."
term 0 24 1920 1056 20 bash --rcfile "$DEMO_HOME/.bashrc" -i -c 'cat notes.txt; exec bash --rcfile "$HOME/.bashrc" -i'
pause 300
xdotool mousemove 900 500
pause 200
glide 4 40 400
press
glide 700 40 700
release
xdotool mousemove 620 160
pause 400
tap super+a
pause 1800
clip_start themes
pause 900
for t in blue gruvbox white black; do
  recolour "$t"
  tap super+a
  pause 1700
done
POSTER_AT=2.2
clip_stop themes 0 0 1120 630
