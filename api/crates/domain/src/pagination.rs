//! Pagination arithmetic independent of storage and transport.

use std::fmt;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PaginationError {
    InvalidPage,
    InvalidPageSize,
    OffsetOverflow,
    LimitOverflow,
}

impl fmt::Display for PaginationError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::InvalidPage => "invalid page",
            Self::InvalidPageSize => "invalid page size",
            Self::OffsetOverflow => "page offset overflow",
            Self::LimitOverflow => "lookahead limit overflow",
        })
    }
}

impl std::error::Error for PaginationError {}

/// Computes the offset for a positive page and page size after caller normalization.
pub fn checked_page_offset_i64(page: i64, page_size: i64) -> Result<i64, PaginationError> {
    if page < 1 {
        return Err(PaginationError::InvalidPage);
    }
    if page_size < 1 {
        return Err(PaginationError::InvalidPageSize);
    }
    (page - 1)
        .checked_mul(page_size)
        .ok_or(PaginationError::OffsetOverflow)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PageRequest {
    pub page: u32,
    pub page_size: u32,
}

impl PageRequest {
    pub fn new(page: u32, page_size: u32, max_page_size: u32) -> Result<Self, PaginationError> {
        if page == 0 {
            return Err(PaginationError::InvalidPage);
        }
        if !(1..=max_page_size).contains(&page_size) {
            return Err(PaginationError::InvalidPageSize);
        }
        Ok(Self { page, page_size })
    }

    pub fn clamped(
        page: Option<u32>,
        page_size: Option<u32>,
        default_page_size: u32,
        max_page_size: u32,
    ) -> Self {
        Self {
            page: page.unwrap_or(1).max(1),
            page_size: page_size
                .unwrap_or(default_page_size)
                .clamp(1, max_page_size.max(1)),
        }
    }

    pub fn offset_u64(self) -> Result<u64, PaginationError> {
        u64::from(
            self.page
                .checked_sub(1)
                .ok_or(PaginationError::InvalidPage)?,
        )
        .checked_mul(u64::from(self.page_size))
        .ok_or(PaginationError::OffsetOverflow)
    }

    pub fn offset_i64(self) -> Result<i64, PaginationError> {
        self.offset_u64()?
            .try_into()
            .map_err(|_| PaginationError::OffsetOverflow)
    }

    pub fn lookahead_limit_i64(self) -> Result<i64, PaginationError> {
        lookahead_limit(self.page_size)
    }

    pub fn limit_i64(self) -> i64 {
        i64::from(self.page_size)
    }
}

fn lookahead_limit(limit: u32) -> Result<i64, PaginationError> {
    i64::from(limit)
        .checked_add(1)
        .ok_or(PaginationError::LimitOverflow)
}

#[derive(Debug, PartialEq, Eq)]
pub struct CountedPage<T> {
    pub items: Vec<T>,
    pub total: u64,
}

impl<T> CountedPage<T> {
    pub fn has_more(&self, req: PageRequest) -> bool {
        req.offset_u64()
            .ok()
            .and_then(|o| o.checked_add(self.items.len() as u64))
            .is_some_and(|end| end < self.total)
    }
}

#[derive(Debug, PartialEq, Eq)]
pub struct PageSlice<T> {
    pub items: Vec<T>,
    pub has_more: bool,
}

impl<T> PageSlice<T> {
    pub fn from_lookahead(mut rows: Vec<T>, req: PageRequest) -> Self {
        let has_more = rows.len() > req.page_size as usize;
        rows.truncate(req.page_size as usize);
        Self {
            items: rows,
            has_more,
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
pub struct CursorRequest<C = String> {
    pub limit: u32,
    pub cursor: Option<C>,
}

impl<C> CursorRequest<C> {
    pub fn clamped(
        limit: Option<u32>,
        cursor: Option<C>,
        default_limit: u32,
        max_limit: u32,
    ) -> Self {
        Self {
            limit: limit.unwrap_or(default_limit).clamp(1, max_limit.max(1)),
            cursor,
        }
    }

    pub fn limit_i64(&self) -> i64 {
        i64::from(self.limit)
    }

    pub fn lookahead_limit_i64(&self) -> Result<i64, PaginationError> {
        lookahead_limit(self.limit)
    }
}

#[derive(Debug, PartialEq, Eq)]
pub struct CursorPage<T, C = String> {
    pub items: Vec<T>,
    pub has_more: bool,
    pub next_cursor: Option<C>,
}

impl<T, C> CursorPage<T, C> {
    pub fn from_lookahead(mut rows: Vec<T>, limit: u32, encode_last: impl FnOnce(&T) -> C) -> Self {
        let has_more = rows.len() > limit as usize;
        rows.truncate(limit as usize);
        let next_cursor = if has_more {
            rows.last().map(encode_last)
        } else {
            None
        };
        Self {
            items: rows,
            has_more,
            next_cursor,
        }
    }
}

#[cfg(test)]
#[path = "_tests/pagination.rs"]
mod tests;
