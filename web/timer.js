// Timers for the queue. Browsers slow page timers in a background tab to one tick per minute;
// timers in a worker keep running, so a long batch goes on while the user does something else.
self.onmessage = ({ data }) => setTimeout(() => self.postMessage(data.id), data.ms);
