import { BRAND } from '@/lib/brand.generated';
import React from "react";
import { Dialog, DialogContent, DialogTitle, DialogTrigger } from "./ui/dialog";
import { VisuallyHidden } from "./ui/visually-hidden";
import { About } from "./About";
import { Mark } from "./Mark";
import { useRecordingState } from "@/contexts/RecordingStateContext";

interface LogoProps {
  isCollapsed: boolean;
}

/** The mark when the sidebar is collapsed, the serif wordmark when it is open. Opens About. */
const Logo = React.forwardRef<HTMLButtonElement, LogoProps>(
  ({ isCollapsed }, ref) => {
    const { isRecording, isPaused } = useRecordingState();
    return (
      <Dialog aria-describedby={undefined}>
        <DialogTrigger asChild>
          {isCollapsed ? (
            <button
              ref={ref}
              type="button"
              className="flex items-center justify-center rounded-control p-1 hover:bg-surface-hover transition-colors"
              aria-label={`About ${BRAND.name}`}
            >
              <Mark size={36} moving={isRecording && !isPaused} />
            </button>
          ) : (
            <button
              ref={ref}
              type="button"
              className="flex items-center gap-1.5 rounded-control px-1 py-0.5 -ml-1 hover:bg-surface-hover transition-colors"
              aria-label={`About ${BRAND.name}`}
            >
              <Mark size={30} moving={isRecording && !isPaused} />
              <span className="font-serif text-xl text-ink">{BRAND.name}</span>
            </button>
          )}
        </DialogTrigger>
        <DialogContent>
          <VisuallyHidden>
            <DialogTitle>About {BRAND.name}</DialogTitle>
          </VisuallyHidden>
          <About />
        </DialogContent>
      </Dialog>
    );
  },
);

Logo.displayName = "Logo";

export default Logo;
