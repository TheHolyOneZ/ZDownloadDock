import { DotsSixVertical } from '@phosphor-icons/react';
import { Reorder, useDragControls } from 'motion/react';
import { type KeyboardEvent, type ReactNode, useEffect, useState } from 'react';

interface SortableProps {
  label: string;
  ids: readonly number[];
  onOrder: (ids: number[]) => void;
  children: (id: number) => ReactNode;
}

export function Sortable({ label, ids, onOrder, children }: SortableProps) {
  const [order, setOrder] = useState<number[]>([...ids]);
  const key = ids.join();
  useEffect(() => setOrder(key === '' ? [] : key.split(',').map(Number)), [key]);
  const settle = (next: number[]) => {
    if (next.join() !== key) onOrder(next);
  };
  const move = (id: number, by: number) => {
    const from = order.indexOf(id);
    const to = from + by;
    if (to < 0 || to >= order.length) return;
    const next = order.toSpliced(from, 1).toSpliced(to, 0, id);
    setOrder(next);
    settle(next);
  };
  return (
    <Reorder.Group as="ul" axis="y" aria-label={label} values={order} onReorder={setOrder}>
      {order.map((id) => (
        <Row key={id} id={id} many={order.length > 1} onMove={move} onSettle={() => settle(order)}>
          {children(id)}
        </Row>
      ))}
    </Reorder.Group>
  );
}

function Row({
  id,
  many,
  onMove,
  onSettle,
  children,
}: {
  id: number;
  many: boolean;
  onMove: (id: number, by: number) => void;
  onSettle: () => void;
  children: ReactNode;
}) {
  const controls = useDragControls();
  const onKeyDown = (event: KeyboardEvent) => {
    if (event.key !== 'ArrowUp' && event.key !== 'ArrowDown') return;
    event.preventDefault();
    onMove(id, event.key === 'ArrowUp' ? -1 : 1);
  };
  return (
    <Reorder.Item
      as="li"
      value={id}
      dragListener={false}
      dragControls={controls}
      onDragEnd={onSettle}
      whileDrag={{ backgroundColor: 'var(--raised)', zIndex: 1 }}
      transition={{ type: 'spring', stiffness: 520, damping: 42 }}
      className="row-line relative flex first:before:hidden min-h-16 items-center gap-3 rounded-[0.9rem] bg-card py-2.5 pr-3 pl-1"
    >
      <button
        type="button"
        aria-label="Move up or down"
        data-hint={many ? 'Drag to change the order' : undefined}
        onPointerDown={(event) => controls.start(event)}
        onKeyDown={onKeyDown}
        className={`grid h-9 w-6 shrink-0 touch-none place-items-center rounded-full text-faint hover:text-text ${many ? '' : 'invisible'}`}
      >
        <DotsSixVertical size={16} weight="bold" />
      </button>
      {children}
    </Reorder.Item>
  );
}
