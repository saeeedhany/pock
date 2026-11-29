ST_SIZE=22
mkdir -p "$DEMO_HOME/docs" "$DEMO_HOME/music" "$DEMO_HOME/photos"
text_file todo.md "$(printf '%s\n' "water the plants" "call the bakery" "finish chapter two")"
text_file notes.txt "$(printf '%s\n' "The market wakes up before the sun does." "" "By noon the streets are full, and an old" "radio plays songs everyone seems to know.")"
text_file .desk '. "$HOME/.bashrc"
p() { printf "\e[90m~\e[0m \e[33m❯\e[0m %s\n" "$1"; }
p ls; ls --color=always; printf "\n"
for row in 0 1; do
  for i in 0 1 2 3 4 5 6 7; do printf "\e[48;5;%dm     \e[0m" $((row * 8 + i)); done
  printf "\n"
done
printf "\n"; p "cat todo.md"; cat todo.md'
term 0 0 10 10 22 bash --rcfile "$DEMO_HOME/.bashrc" -i -c 'cat notes.txt; exec bash --rcfile "$HOME/.bashrc" -i'
term 0 0 10 10 22 bash --rcfile "$DEMO_HOME/.desk" -i
pause 300
xdotool mousemove 12 50
press
glide 750 50 700
release
glide 380 95 300
pause 300
tap super+a
pause 1800
clip_start themes
pause 900
for t in blue gruvbox white black; do
  recolour "$t"
  pause 1700
done
POSTER_AT=3.4
clip_stop themes 0 0 1920 720
