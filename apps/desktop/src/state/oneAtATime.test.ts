import { describe, expect, it } from "vitest";

import { OneAtATime } from "./oneAtATime";

const settled = () => new Promise((done) => setTimeout(done, 0));

describe("OneAtATime", () => {
  it("gives one turn at a time, the urgent one next", async () => {
    const turns = new OneAtATime();
    const order: string[] = [];
    const take = (name: string, first?: boolean) => {
      const turn = turns.take(first);
      void turn.granted.then(() => order.push(name));
      return turn;
    };
    const a = take("a");
    const b = take("b");
    const c = take("c");
    const viewer = take("viewer", true);
    await settled();
    expect(order).toEqual(["a"]);

    c.done();
    a.done();
    await settled();
    expect(order).toEqual(["a", "viewer"]);

    a.done();
    viewer.done();
    await settled();
    expect(order).toEqual(["a", "viewer", "b"]);
    b.done();
    take("d");
    await settled();
    expect(order).toEqual(["a", "viewer", "b", "d"]);
  });
});
