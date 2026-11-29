# pock: popup follows the cursor

## Intent

The popup should feel alive and never sit on top of the text being read. It follows the mouse by default. A key pins it in place, and once pinned it can be dragged anywhere. The popup is driven from the keyboard; mouse buttons inside it stay available but are secondary.

## Goals

1. When the popup opens it follows the pointer at a fixed offset (the same gap as today, below and to the right), moving with every pointer move, with no lag.
2. Near a monitor edge it flips to the other side of the pointer, using the same rules as the current placement. Moving onto another monitor places it within that monitor, and the height cap follows that monitor.
3. A pin key (default `space`, configurable as `keys.pin`) freezes the popup where it is. Pressing it again resumes following, and the popup jumps back to the pointer offset.
4. While pinned, pressing the left button on the popup (anywhere except a button) and moving drags it. The drag keeps the grab point under the pointer and is clamped to the monitor.
5. A small pin mark in the popup header shows when it is pinned.
6. Every new popup starts in follow mode, at the pointer. A pinned position is not remembered between popups.

## Non goals

1. Easing or animation while following.
2. Remembering positions between popups.
3. Scrolling with the wheel while following. The wheel reaches the popup only when the pointer is over it, so it works while pinned. `j` and `k` always work.

## Anti goals

1. The popup must never cover the pointer or the point just selected while following.
2. Following must not make typing, clicking or scrolling in other programs slower, and it must not steal pointer events.
3. Following must not raise CPU use noticeably while the popup is closed. It listens only while the popup is open.

## Constraints

1. Pointer movement comes from XInput2 raw motion on the root window, which reaches pock whatever window is under the pointer, without grabbing the pointer. Each batch of pending events is coalesced into one position query and one move.
2. A click outside still closes the popup, pinned or not. A click on the popup while following cannot happen, because the popup is offset from the pointer.
3. In the language picker, `space` types a space as before. The pin key acts only outside the picker.
4. Moving the window must not trigger a rerender unless the monitor changes.

## Approaches

1. **Pin key (chosen).** It follows by default, a key pins it, and once pinned it can be dragged. It is predictable and keyboard first.
2. **Settles by itself.** It follows until the pointer moves far away, then stays. Rejected: it would stop at moments the user did not choose.

## Left to the builder

1. How the controller models follow and pinned state, and how the daemon applies moves.
2. The exact look of the pin mark, within the current theme roles.
3. Telling a press on a button apart from the start of a drag, with a small movement threshold.
