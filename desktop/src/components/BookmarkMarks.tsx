import { clock } from '@/lib/format';

export const BookmarkIcon = ({ size = 11 }: { size?: number }) => (
  <svg viewBox="0 0 16 16" width={size} height={size} aria-hidden="true" focusable="false">
    <path d="M4 2h8v12l-4-3.2L4 14z" fill="rgb(var(--accent-strong))" />
  </svg>
);

/** Beside the words a bookmark was made at */
export function BookmarkMarks({ times }: { times: number[] | undefined }) {
  return times?.map((time) => (
    <span key={time} className="bookmark-mark">
      <BookmarkIcon />
      Bookmark {clock(time)}
    </span>
  ));
}
