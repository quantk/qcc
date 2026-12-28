// The models' own code is fetched with the first of them, like the library that draws them.

import { type ComponentProps, Suspense, lazy } from "react";

import { modelBox } from "./mediaParts";

const Model = lazy(() => import("./Model").then((module) => ({ default: module.FileModel })));

export function FileModel(props: ComponentProps<typeof Model>) {
  return (
    <Suspense fallback={<span className={modelBox(props.fill)} />}>
      <Model {...props} />
    </Suspense>
  );
}
