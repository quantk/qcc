// Runs on the audio thread: hands the page the microphone's sound as 16 kHz mono PCM, 50 ms at a
// time. Plain JavaScript, since the browser loads it as it is.

const RATE = 16000;
const PIECE = RATE / 20;

class Capture extends AudioWorkletProcessor {
  constructor() {
    super();
    this.piece = new Int16Array(PIECE);
    this.filled = 0;
    // The context usually runs at 16 kHz already; where it could not, samples are averaged.
    this.step = sampleRate / RATE;
    this.due = this.step;
    this.sum = 0;
    this.count = 0;
    this.over = false;
    this.port.onmessage = () => {
      this.send();
      this.port.postMessage(null);
      this.over = true;
    };
  }

  send() {
    if (this.filled === 0) return;
    const pcm = this.piece.slice(0, this.filled);
    this.filled = 0;
    this.port.postMessage(pcm, [pcm.buffer]);
  }

  put(value) {
    this.piece[this.filled++] = Math.max(-1, Math.min(1, value)) * 32767;
    if (this.filled === PIECE) this.send();
  }

  process([channels]) {
    if (this.over) return false;
    const [sound] = channels;
    if (!sound) return true;
    for (const sample of sound) {
      this.sum += sample;
      this.count++;
      this.due -= 1;
      if (this.due > 0) continue;
      this.put(this.sum / this.count);
      this.sum = 0;
      this.count = 0;
      this.due += this.step;
    }
    return true;
  }
}

registerProcessor("qcc-capture", Capture);
