// The project's mark (docs/branding/rmfakecloud-mark.svg): a tablet with a cloud, in the pen colour.
export default function Logo({ size = 24 }) {
  return (
    <svg className="logo" viewBox="0 0 96 96" width={size} height={size} fill="none" aria-hidden="true">
      <rect x="19" y="7" width="58" height="82" rx="11" stroke="currentColor" strokeWidth="6" />
      <path d="M36.5 63.5 H59.5 A8.5 8.5 0 0 0 60.6 46.6 A12 12 0 0 0 37.6 43.2 A10.2 10.2 0 0 0 36.5 63.5 Z" fill="currentColor" />
    </svg>
  );
}
