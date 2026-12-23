import type { Item, Thread } from "../../api/protocol.gen";
import { useUi } from "../registry";

export function ReplyFooters({ item, thread }: { item: Item; thread: Thread }) {
  const footers = useUi((snapshot) => snapshot.replyFooters);
  return footers.map(({ id, render: Footer }) => <Footer key={id} item={item} thread={thread} />);
}
