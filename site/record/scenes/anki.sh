browser article.html
anki_up
xdotool mousemove 1300 760
pause 400
clip_start anki
pause 600
glide 972 556 900
clicks 2
pause 400
tap super+a
pause 2000
tap f
pause 1800
tap Escape
pause 200
anki_call '{"action":"guiDeckBrowser","version":6}' >/dev/null
pause 1200
glide 1288 204 900
click
pause 1000
glide 1589 206 600
click
pause 1600
tap space
pause 3200
anki_call '{"action":"deleteDecks","version":6,"params":{"decks":["pock"],"cardsToo":true}}' >/dev/null
anki_call '{"action":"guiDeckBrowser","version":6}' >/dev/null
pause 300
glide 600 900 800
click
glide 1300 760 700
pause 700
POSTER_AT=4.6
clip_stop anki 0 0 1920 1080
