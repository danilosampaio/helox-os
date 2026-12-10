Recover what Helox OS recorded on the USB stick during its last session on the real PC, and show me the bugs and improvements that were captured.

Context: the Helox live image (this repository) writes to the stick itself the system's log, screenshots and screen recordings, each event with a number (`E012` asked for by me, `A012` automatic) that is in the file's name, drawn in a corner of the picture and in the log line of that moment. What I wrote about each event is in the log as `E012 description: ...`. Details in "The record of a session" in `docs/real-hardware/README.md`.

Steps:
1. With the stick plugged in, run `./read-stick-logs.py` at the root of the repository (no sudo needed). It creates `stick-logs/<now>/<start>/` for each start of the system, with `log.txt`, `events.md`, the screenshots (`.png`), the recordings (`.avi`) and, for each recording, a `-frames` folder with one frame every 2 s. If it does not find the `HELOX LOGS` partition, say so and stop.
2. Work on the most recent start (the last name in alphabetical order), unless I ask for another one in $ARGUMENTS. If its log is empty or there is no new start since the last time, say so.
3. Read `events.md`: the table of events (with what I wrote) and the log lines that look like trouble.
4. For each `E` event (asked for by me): look at the screenshot, or at the recording's frames in order; read `log.txt` around the line given (some 40 lines before and after), including the system report (`helox-report`) that goes with it; and relate what the picture shows to what the log says at that moment. My description says what I was seeing: it is the starting point.
5. Look also at the `A` events of crashes, the network reports (`helox-report`: addresses, ping, download times), the counters of the network card's driver (`RTL8125:`) and, if a restart or shutdown was asked for, whether the log reached `websession: reboot asked for` and what came after.
6. Answer briefly, in the language I write in: a list of the problems found, one per item, each with the event's number, the file, the line of `log.txt` (`path:line`) and the likely cause when the log allows saying it; keep bugs apart from the improvements I described. Say what could not be concluded from the record alone.
7. Do not fix anything yet: end by asking which item to start with.
