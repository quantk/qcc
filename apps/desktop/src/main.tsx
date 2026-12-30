import { StrictMode } from "react";
import { createRoot } from "react-dom/client";

import { backendApi } from "./api/api";
import { native } from "./api/platform";
import { WebSocketApi, webSocketUrl } from "./api/web";
import { builtinModules } from "./modules";
import { App } from "./shell/App";
import { AppStore, provideStore } from "./state/store";
import { startAnimationClock } from "./ui/animationClock";
import { ui } from "./ui/registry";
import "./styles.css";

startAnimationClock(document);

const store = new AppStore(native ? backendApi : new WebSocketApi(webSocketUrl()));
provideStore(store);
store.start();
for (const module of builtinModules) ui.activate(module);
// Open tabs of a kind no module draws any more are let go.
store.dropUnknownTabKinds(ui.hasTabKind);
// The daemon lists the blocks for `qcc desktop layout`, plugins' ones as they come and go.
const publishBlocks = () => store.publishBlocks(ui.getSnapshot().blocks);
publishBlocks();
ui.subscribe(publishBlocks);

createRoot(document.getElementById("root")!).render(
  <StrictMode>
    <App />
  </StrictMode>,
);
