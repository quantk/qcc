// Pure: turns at something there is one of, taken in the order asked.

export type Turn = {
  /** Resolves when the turn comes; never for one given up before that. */
  granted: Promise<void>;
  /** Ends the turn, or gives up waiting for it. */
  done: () => void;
};

export class OneAtATime {
  private holder: object | null = null;
  private waiting: { turn: object; grant: () => void }[] = [];

  /** `first` goes ahead of those who already wait, as what the user asked to see does. */
  take(first = false): Turn {
    const turn = {};
    let grant!: () => void;
    const granted = new Promise<void>((resolve) => (grant = resolve));
    this.waiting[first ? "unshift" : "push"]({ turn, grant });
    this.pass();
    return {
      granted,
      done: () => {
        this.waiting = this.waiting.filter((waiting) => waiting.turn !== turn);
        if (this.holder === turn) this.holder = null;
        this.pass();
      },
    };
  }

  private pass() {
    if (this.holder !== null) return;
    const next = this.waiting.shift();
    if (!next) return;
    this.holder = next.turn;
    next.grant();
  }
}
