import { expect, test } from 'bun:test';
import { bookmarksByLine, bookmarkTimes } from '../../src/lib/bookmarks';

test('bookmarks are read from the notes as the desktop and the iPhone write them', () => {
  const notes = 'Ask Sam about the gate.\n- Bookmark at 01:05\n- Bookmark at 1:05\n* Bookmark at 1:02:05\n- Bookmark at noon\nMy Bookmark at 0:09 was wrong';
  expect(bookmarkTimes(notes)).toEqual([65, 3725]);
  expect(bookmarkTimes(null)).toEqual([]);
});

test('a bookmark stands at the line being said', () => {
  const lines = [{ id: 'a', start: 2.4 }, { id: 'b', start: 7.5 }, { id: 'c', start: 20 }];
  // Before anybody spoke; in the second a line began; in a silence, after what was said last
  expect([...bookmarksByLine([0, 7, 15, 90], lines)]).toEqual([['a', [0]], ['b', [7, 15]], ['c', [90]]]);
  expect(bookmarksByLine([5], []).size).toBe(0);
});
