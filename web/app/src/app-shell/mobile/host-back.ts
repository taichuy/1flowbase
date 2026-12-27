import { useLayoutEffect, useRef } from 'react';
import { registerHostBack } from '../../shared/surface/host-control';

export function useHostBack(open: boolean, close: () => void) {
  const current = useRef(close);
  current.current = close;
  useLayoutEffect(() => {
    if (open)
      return registerHostBack(() => {
        current.current();
        return true;
      });
  }, [open]);
}
