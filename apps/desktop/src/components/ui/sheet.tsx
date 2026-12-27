import * as React from "react"
import { Dialog as DialogPrimitive } from "@base-ui/react/dialog"
import { Drawer as DrawerPrimitive } from "@base-ui/react/drawer"
import { cn } from "@/lib/utils";
import { XIcon } from "lucide-react"

import { Button } from "@/components/ui/button"
import {
  Dialog,
  DialogClose,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
  DialogTrigger,
} from "@/components/ui/dialog"
import { useMediaQuery } from "@/hooks/use-media-query"
import { NARROW } from "@/state/layout"
import { initialDialogFocus } from "@/ui/dialogFocus"

/*
 * A dialog that is a centered `Dialog` on a wide screen and a bottom sheet on a phone's. Its
 * parts take the props of `Dialog`'s, so a dialog moves to it by renaming `Dialog*` to `Sheet*`.
 * Which of the two it is, is decided once by the root and read by the parts drawn differently.
 */
const BottomSheet = React.createContext(false)

function Sheet({
  children,
  ...props
}: Omit<DialogPrimitive.Root.Props, "children"> & { children?: React.ReactNode }) {
  const bottom = useMediaQuery(NARROW)
  return (
    <BottomSheet.Provider value={bottom}>
      {bottom ? (
        <DrawerPrimitive.Root {...(props as DrawerPrimitive.Root.Props)}>
          <DrawerPrimitive.VirtualKeyboardProvider>{children}</DrawerPrimitive.VirtualKeyboardProvider>
        </DrawerPrimitive.Root>
      ) : (
        <Dialog {...props}>{children}</Dialog>
      )}
    </BottomSheet.Provider>
  )
}

// Base UI's drawer reuses the dialog's trigger, close, title and description as they are.
const SheetTrigger = DialogTrigger
const SheetClose = DialogClose
const SheetTitle = DialogTitle
const SheetDescription = DialogDescription

type SheetContentProps = Omit<React.ComponentProps<typeof DialogContent>, "className"> & {
  className?: string
}

function SheetContent(props: SheetContentProps) {
  return React.useContext(BottomSheet) ? <BottomSheetContent {...props} /> : <DialogContent {...props} />
}

/**
 * The phone's form: full width from the bottom, up to 90% of the screen, a handle to drag it
 * down by, the content scrolling under a footer that stays, and room for the home indicator.
 * A wide screen's `sm:max-w-*` in `className` has no effect here.
 */
function BottomSheetContent({
  className,
  children,
  showCloseButton = true,
  initialFocus,
  ref,
  ...props
}: SheetContentProps) {
  const popup = React.useRef<HTMLDivElement | null>(null)
  const setPopup = React.useCallback(
    (element: HTMLDivElement | null) => {
      popup.current = element
      if (typeof ref === "function") ref(element)
      else if (ref) ref.current = element
    },
    [ref]
  )
  return (
    <DrawerPrimitive.Portal>
      <DrawerPrimitive.Backdrop
        data-slot="sheet-overlay"
        className="fixed inset-0 isolate z-50 min-h-dvh bg-black/30 opacity-[calc(1-var(--drawer-swipe-progress,0))] transition-opacity duration-(--motion-base) ease-standard data-starting-style:opacity-0 data-ending-style:opacity-0 data-swiping:duration-0"
      />
      <DrawerPrimitive.Viewport className="fixed inset-0 z-50 flex items-end justify-center">
        <DrawerPrimitive.Popup
          data-slot="sheet-content"
          ref={setPopup}
          // A sheet is opened by a finger: focusing a field would bring the keyboard over it.
          initialFocus={(openType) => initialDialogFocus(initialFocus, popup.current, openType, true)}
          className={cn(
            "relative flex max-h-[90dvh] w-full flex-col rounded-t-sheet bg-popover pb-[env(safe-area-inset-bottom,0px)] text-sm text-popover-foreground ring-1 ring-foreground/10 outline-none",
            "[transform:translateY(var(--drawer-swipe-movement-y,0px))] transition-transform duration-(--motion-base) ease-standard data-starting-style:[transform:translateY(100%)] data-ending-style:[transform:translateY(100%)] data-swiping:select-none"
          )}
          {...(props as DrawerPrimitive.Popup.Props)}
        >
          <div aria-hidden className="mx-auto mt-2 mb-1 h-1 w-10 shrink-0 rounded-full bg-border" />
          <DrawerPrimitive.Content
            className={cn(
              "grid min-h-0 flex-1 grid-cols-1 gap-4 overflow-y-auto overscroll-contain px-gutter pt-2 pb-4",
              stripWideWidth(className)
            )}
          >
            {children}
          </DrawerPrimitive.Content>
          {showCloseButton && (
            <DrawerPrimitive.Close
              render={<Button variant="ghost" className="absolute top-2 right-2" size="icon-sm" />}
            >
              <XIcon />
              <span className="sr-only">Close</span>
            </DrawerPrimitive.Close>
          )}
        </DrawerPrimitive.Popup>
      </DrawerPrimitive.Viewport>
    </DrawerPrimitive.Portal>
  )
}

/** A dialog's `sm:max-w-*` would cap the sheet's width on a large phone. */
function stripWideWidth(className: string | undefined): string | undefined {
  return className
    ?.split(/\s+/)
    .filter((name) => !/^(sm|md|lg):max-w-/.test(name))
    .join(" ")
}

const SheetHeader = DialogHeader

function SheetFooter({
  className,
  showCloseButton = false,
  children,
  ...props
}: React.ComponentProps<"div"> & { showCloseButton?: boolean }) {
  const bottom = React.useContext(BottomSheet)
  const close = showCloseButton && <SheetClose render={<Button variant="outline" />}>Close</SheetClose>
  if (!bottom) {
    return (
      <DialogFooter className={className} {...props}>
        {children}
        {close}
      </DialogFooter>
    )
  }
  return (
    <div
      data-slot="sheet-footer"
      className={cn(
        // Stays at the foot while the content scrolls, so it must not be see-through. Sticky
        // offsets count from inside the scroller's padding, which the footer covers.
        "sticky -bottom-4 -mx-4 -mb-4 flex flex-col-reverse gap-2 border-t bg-[color-mix(in_oklab,var(--muted)_50%,var(--popover))] p-4",
        className
      )}
      {...props}
    >
      {children}
      {close}
    </div>
  )
}

export {
  Sheet,
  SheetClose,
  SheetContent,
  SheetDescription,
  SheetFooter,
  SheetHeader,
  SheetTitle,
  SheetTrigger,
}
