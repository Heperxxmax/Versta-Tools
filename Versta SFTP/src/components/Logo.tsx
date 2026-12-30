interface LogoMarkProps {
  size?: number;
  className?: string;
}

export function LogoMark({ size = 24, className }: LogoMarkProps) {
  return (
    <svg
      width={size}
      height={size}
      viewBox="13 13 46 46"
      fill="currentColor"
      className={className}
      style={{ display: 'block' }}
      aria-hidden="true"
    >
      <path className="logo-arrow" d="M15 30 23 22H42V13L58 26 42 39V30Z" />
      <path className="logo-arrow" d="M57 42 49 50H30V59L14 46 30 33V42Z" />
    </svg>
  );
}
