// Production ranges are half-open intervals of complete message indices.
module Paging {
  newtype {:nativeType "ulong"} Index = x | 0 <= x < 0x10000000000000000

  function Min(a: Index, b: Index): Index { if a < b then a else b }
  function Max(a: Index, b: Index): Index { if a > b then a else b }
  function Sub(a: Index, b: Index): Index { a - Min(a, b) }

  function Bound(start: Index, end: Index, total: Index, capacity: Index):
    (window: (Index, Index))
    ensures window.0 == Min(start, total)
    ensures window.0 <= window.1 <= total && window.1 - window.0 <= capacity
    ensures window.1 == window.0 + Min(Sub(Min(end, total), window.0), capacity)
  {
    var first := Min(start, total);
    (first, first + Min(Sub(Min(end, total), first), capacity))
  }

  function Tail(start: Index, total: Index, capacity: Index): (window: (Index, Index))
    ensures window.1 == total && window.0 <= total && total - window.0 <= capacity
    ensures window.0 == Max(Min(start, total), Sub(total, capacity))
  {
    (Max(Min(start, total), Sub(total, capacity)), total)
  }

  function Seek(target: Index, total: Index, page: Index, initial: Index):
    (window: (Index, Index))
    requires page < initial
    ensures window.0 <= window.1 <= total && window.1 - window.0 == Min(total, initial)
    ensures total > 0 ==> window.0 <= Min(target, total - 1) < window.1
  {
    var first := Min(Sub(target, page), Sub(total, initial));
    (first, first + Min(total, initial))
  }

  // The UI measures the protected rows. A replacement grows toward the near edge
  // and fits within capacity by dropping rows only on the opposite side.
  function Step(start: Index, end: Index, total: Index, keepStart: Index, keepEnd: Index,
                nearOlder: bool, nearNewer: bool, page: Index, capacity: Index):
    (window: (Index, Index))
    requires start <= keepStart <= keepEnd <= end <= total
    requires end - start <= capacity
    ensures window.0 <= keepStart <= keepEnd <= window.1 <= total
    ensures window.1 - window.0 <= capacity
    ensures window.0 < start ==> nearOlder && start - window.0 <= page && window.1 <= end
    ensures window.1 > end ==> nearNewer && window.1 - end <= page && start <= window.0
    ensures window != (start, end) ==> window.0 < start || window.1 > end
    ensures start == end || (!nearOlder && !nearNewer) ==> window == (start, end)
    ensures start < end && nearOlder && page > 0 && start > 0 && keepEnd - start < capacity ==>
              window.0 < start
    ensures (start < end && nearNewer && page > 0 && end < total && end - keepStart < capacity &&
             (!nearOlder || start == 0 || keepEnd - start == capacity)) ==> window.1 > end
  {
    var older := Min(page, Min(start, capacity - (keepEnd - start)));
    var newer := Min(page, Min(total - end, capacity - (end - keepStart)));
    if start == end then (start, end)
    else if nearOlder && older > 0 then Bound(start - older, end, total, capacity)
    else if nearNewer && newer > 0 then Tail(start, end + newer, capacity)
    else (start, end)
  }
}
