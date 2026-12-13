#![allow(warnings, unconditional_panic)]
#![allow(nonstandard_style)]
#![cfg_attr(any(), rustfmt::skip)]

pub mod _module {

}
/// Paging.dfy(2,1)
pub mod Paging {
    pub use ::std::cmp::PartialEq;
    pub use ::std::cmp::Eq;
    pub use ::std::hash::Hash;
    pub use ::std::hash::Hasher;
    pub use ::std::default::Default;
    pub use ::dafny_runtime::DafnyPrint;
    pub use ::std::fmt::Formatter;
    pub use ::std::fmt::Result;
    pub use ::std::ops::Deref;
    pub use ::std::mem::transmute;
    pub use ::std::ops::Add;
    pub use ::std::ops::Sub;
    pub use ::std::ops::Mul;
    pub use ::std::ops::Div;
    pub use ::std::cmp::PartialOrd;
    pub use ::std::option::Option;
    pub use ::std::cmp::Ordering;

    pub struct _default {}

    impl _default {
        /// Paging.dfy(5,3)
        pub fn Min(a: u64, b: u64) -> u64 {
            if a < b {
                a
            } else {
                b
            }
        }
        /// Paging.dfy(6,3)
        pub fn Max(a: u64, b: u64) -> u64 {
            if b < a {
                a
            } else {
                b
            }
        }
        /// Paging.dfy(7,3)
        pub fn Sub(a: u64, b: u64) -> u64 {
            a - _default::Min(a, b)
        }
        /// Paging.dfy(9,3)
        pub fn Bound(start: u64, end: u64, total: u64, capacity: u64) -> (u64, u64) {
            let mut first: u64 = _default::Min(start, total);
            (
                first,
                first + _default::Min(_default::Sub(_default::Min(end, total), first), capacity)
            )
        }
        /// Paging.dfy(19,3)
        pub fn Tail(start: u64, total: u64, capacity: u64) -> (u64, u64) {
            (
                _default::Max(_default::Min(start, total), _default::Sub(total, capacity)),
                total
            )
        }
        /// Paging.dfy(26,3)
        pub fn Seek(target: u64, total: u64, page: u64, initial: u64) -> (u64, u64) {
            let mut first: u64 = _default::Min(_default::Sub(target, page), _default::Sub(total, initial));
            (
                first,
                first + _default::Min(total, initial)
            )
        }
        /// Paging.dfy(38,3)
        pub fn Step(start: u64, end: u64, total: u64, keepStart: u64, keepEnd: u64, nearOlder: bool, nearNewer: bool, page: u64, capacity: u64) -> (u64, u64) {
            let mut older: u64 = _default::Min(page, _default::Min(start, capacity - (keepEnd - start)));
            let mut newer: u64 = _default::Min(page, _default::Min(total - end, capacity - (end - keepStart)));
            if start == end {
                (
                    start,
                    end
                )
            } else {
                if nearOlder && 0 < older {
                    _default::Bound(start - older, end, total, capacity)
                } else {
                    if nearNewer && 0 < newer {
                        _default::Tail(start, end + newer, capacity)
                    } else {
                        (
                            start,
                            end
                        )
                    }
                }
            }
        }
    }

    /// Paging.dfy(3,3)
    #[derive(Clone, Copy)]
    #[repr(transparent)]
    pub struct Index(pub u64);

    impl PartialEq
        for Index {
        fn eq(&self, other: &Self) -> bool {
            self.0 == other.0
        }
    }

    impl Eq
        for Index {}

    impl Hash
        for Index {
        fn hash<_H: Hasher>(&self, _state: &mut _H) {
            Hash::hash(&self.0, _state)
        }
    }

    impl Index {
        /// Constraint check
        pub fn is(_source: u64) -> bool {
            return true;
        }
    }

    impl Default
        for Index {
        /// An element of Index
        fn default() -> Self {
            Index(Default::default())
        }
    }

    impl DafnyPrint
        for Index {
        /// For Dafny print statements
        fn fmt_print(&self, _formatter: &mut Formatter, in_seq: bool) -> Result {
            DafnyPrint::fmt_print(&self.0, _formatter, in_seq)
        }
    }

    impl Deref
        for Index {
        type Target = u64;
        fn deref(&self) -> &Self::Target {
            &self.0
        }
    }

    impl Index {
        /// SAFETY: The newtype is marked as transparent
        pub fn _from_ref(o: &u64) -> &Self {
            unsafe {
                transmute(o)
            }
        }
    }

    impl Add
        for Index {
        type Output = Index;
        fn add(self, other: Self) -> Self {
            Index(self.0 + other.0)
        }
    }

    impl Sub
        for Index {
        type Output = Index;
        fn sub(self, other: Self) -> Self {
            Index(self.0 - other.0)
        }
    }

    impl Mul
        for Index {
        type Output = Index;
        fn mul(self, other: Self) -> Self {
            Index(self.0 * other.0)
        }
    }

    impl Div
        for Index {
        type Output = Index;
        fn div(self, other: Self) -> Self {
            Index(self.0 / other.0)
        }
    }

    impl PartialOrd
        for Index {
        fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
            PartialOrd::partial_cmp(&self.0, &other.0)
        }
    }
}