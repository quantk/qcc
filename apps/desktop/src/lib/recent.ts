/** Keeps what was used last, up to a total weight. */
export class Recent<T> {
  private readonly kept = new Map<string, { value: T; weight: number }>();
  private total = 0;

  constructor(private readonly limit: number) {}

  has(key: string): boolean {
    return this.kept.has(key);
  }

  get(key: string): T | undefined {
    const found = this.kept.get(key);
    if (!found) return undefined;
    // A map keeps the order of insertion: the first is the one used longest ago.
    this.kept.delete(key);
    this.kept.set(key, found);
    return found.value;
  }

  set(key: string, value: T, weight: number): void {
    this.drop(key);
    if (weight > this.limit) return;
    this.kept.set(key, { value, weight });
    this.total += weight;
    for (const oldest of this.kept.keys()) {
      if (this.total <= this.limit) break;
      this.drop(oldest);
    }
  }

  private drop(key: string): void {
    const found = this.kept.get(key);
    if (!found) return;
    this.kept.delete(key);
    this.total -= found.weight;
  }
}
