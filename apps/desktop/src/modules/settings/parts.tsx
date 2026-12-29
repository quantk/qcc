// What a page of the settings is made of, for the modules that add pages of their own too.

import { SectionHeading } from "../../ui/kit/SectionHeading";

/** `below` has the whole width, for a control that needs it. */
export function Setting(props: { title: string; hint: string; children: React.ReactNode; below?: React.ReactNode }) {
  return (
    <section className="flex flex-wrap items-center justify-between gap-x-6 gap-y-2 border-b py-4 last:border-b-0">
      <div className="min-w-60 flex-1">
        <h4 className="text-sm font-semibold">{props.title}</h4>
        <p className="text-compact text-muted-foreground">{props.hint}</p>
      </div>
      <div className="flex max-w-full shrink-0 items-center gap-2">{props.children}</div>
      {props.below && <div className="basis-full">{props.below}</div>}
    </section>
  );
}

/** `actions` stand across from the title. */
export function Group(props: { title: string; actions?: React.ReactNode; children: React.ReactNode }) {
  return (
    <section className="flex flex-col">
      <SectionHeading actions={props.actions}>{props.title}</SectionHeading>
      {props.children}
    </section>
  );
}
