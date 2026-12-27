// One cursor-paged list: page 1 for a new query, Next follows `next_cursor`,
// Previous goes back through the cursors already seen. Stale responses (an
// older query answering late) are dropped.
import { useCallback, useEffect, useRef, useState } from "react";
import { ApiError, type ApiErrorCode, authorized, type List } from "./api";
import { useAuth } from "./auth/context";

export interface CursorList<T> {
  items: T[];
  page: number;
  loading: boolean;
  error: ApiErrorCode | null;
  hasNext: boolean;
  hasPrevious: boolean;
  next(): void;
  previous(): void;
  retry(): void;
}

export function useCursorList<T>(
  load: (token: string | null, cursor: string | null) => Promise<List<T>>,
  queryKey: string,
): CursorList<T> {
  const auth = useAuth();
  // cursors[i] = cursor that loads page i + 1 (page 1 has none).
  const [cursors, setCursors] = useState<Array<string | null>>([null]);
  const [index, setIndex] = useState(0);
  const [data, setData] = useState<List<T> | null>(null);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<ApiErrorCode | null>(null);
  const [attempt, setAttempt] = useState(0);
  const request = useRef(0);

  useEffect(() => {
    setCursors([null]);
    setIndex(0);
  }, [queryKey]);

  const cursor = cursors[index] ?? null;
  useEffect(() => {
    const id = ++request.current;
    setLoading(true);
    setError(null);
    void (async () => {
      try {
        const result = await authorized(auth, (token) => load(token, cursor));
        if (id !== request.current) return;
        setData(result);
      } catch (e) {
        if (id !== request.current) return;
        setError(e instanceof ApiError ? e.code : "generic");
      } finally {
        if (id === request.current) setLoading(false);
      }
    })();
    // Callers pass a new `load` closure on every render; `queryKey` names the query it runs.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [queryKey, cursor, attempt, auth]);

  const nextCursor = data?.next_cursor ?? null;
  const next = useCallback(() => {
    if (!nextCursor) return;
    setCursors((c) => [...c.slice(0, index + 1), nextCursor]);
    setIndex((i) => i + 1);
  }, [index, nextCursor]);
  const previous = useCallback(() => setIndex((i) => Math.max(0, i - 1)), []);
  const retry = useCallback(() => setAttempt((a) => a + 1), []);

  return {
    items: data?.items ?? [],
    page: index + 1,
    loading,
    error,
    hasNext: !loading && !!nextCursor,
    hasPrevious: index > 0,
    next,
    previous,
    retry,
  };
}
