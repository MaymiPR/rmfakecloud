# Passcode reset

A reMarkable 1 or 2 with a forgotten passcode asks the cloud to approve a reset. rmfakecloud answers that request,
so a locked reMarkable is recovered without reMarkable's cloud. Later models use a recovery code or a factory reset
instead.

1. After several wrong passcodes, the reMarkable offers **swipe to unlock** at the bottom of the screen. Swipe it,
   then choose **Reset passcode**.
2. Sign in to the web ui. A bar at the top of every page names the reMarkable that asks.
3. Choose **Approve reset**. The reMarkable lets you set a new passcode.

If you did not ask for the reset, choose **Dismiss**: the request is removed and the reMarkable cannot complete it.

Requests are kept in memory only and expire after 24 hours. If the server restarts before you approve, start the
reset on the reMarkable again.
