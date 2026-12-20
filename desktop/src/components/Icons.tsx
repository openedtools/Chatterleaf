// Small line icons, drawn in the text colour

const base = { width: 15, height: 15, viewBox: '0 0 16 16', fill: 'none', stroke: 'currentColor', strokeWidth: 1.3, strokeLinecap: 'round', strokeLinejoin: 'round', 'aria-hidden': true, focusable: false } as const;

export const FolderIcon = () => (
  <svg {...base}>
    <path d="M1.8 4.2v8.1c0 .5.4.9.9.9h10.6c.5 0 .9-.4.9-.9V5.9c0-.5-.4-.9-.9-.9H7.6L6.2 3.3H2.7c-.5 0-.9.4-.9.9z" />
  </svg>
);

export const StackIcon = () => (
  <svg {...base}>
    <rect x="2" y="5" width="12" height="8.5" rx="1" />
    <path d="M3.5 3.2h9M5 1.6h6" />
  </svg>
);

export const HomeIcon = () => (
  <svg {...base}>
    <path d="M2.2 7.4 8 2.6l5.8 4.8M3.8 6.2v7.2h8.4V6.2" />
  </svg>
);

export const CalendarIcon = () => (
  <svg {...base}>
    <rect x="2" y="3" width="12" height="11" rx="1.2" />
    <path d="M2 6.4h12M5.2 1.6v2.6M10.8 1.6v2.6" />
  </svg>
);

export const ClockIcon = () => (
  <svg {...base}>
    <circle cx="8" cy="8" r="6" />
    <path d="M8 4.6V8l2.3 1.5" />
  </svg>
);

export const ReadIcon = () => (
  <svg {...base}>
    <path d="M8 3.6C6.5 2.6 4.3 2.3 2 2.6v10c2.3-.3 4.5 0 6 1 1.5-1 3.7-1.3 6-1v-10c-2.3-.3-4.5 0-6 1zM8 3.6v10" />
  </svg>
);

export const ColumnsIcon = () => (
  <svg {...base}>
    <rect x="1.8" y="2.6" width="12.4" height="10.8" rx="1" />
    <path d="M5.6 2.6v10.8M10.2 2.6v10.8" />
  </svg>
);

export const WaveIcon = () => (
  <svg {...base}>
    <path d="M2 8h1.2M4.6 5.4v5.2M7 3v10M9.4 5.6v4.8M11.8 4.4v7.2M14 8h0" />
  </svg>
);

export const PeopleIcon = () => (
  <svg {...base}>
    <circle cx="6" cy="5.5" r="2.2" />
    <path d="M2.2 13c.4-2.2 1.9-3.4 3.8-3.4s3.4 1.2 3.8 3.4" />
    <circle cx="11.2" cy="6.2" r="1.7" />
    <path d="M10.6 9.7c1.6 0 2.8 1 3.2 2.8" />
  </svg>
);
