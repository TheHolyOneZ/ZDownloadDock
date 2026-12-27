export function Flip({ children, className = '' }: { children: string; className?: string }) {
  return (
    <span key={children} className={`flip ${className}`}>
      {children}
    </span>
  );
}
