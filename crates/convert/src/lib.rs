//! A reMarkable PDF and notebook, each made from the other. The server's switch and the tablet's own converter
//! (`tablet/convert`) share this code, so a document converted on the tablet and one converted by the server come
//! out the same.

pub mod carry;
pub mod difflib;
pub mod doc;
pub mod mdline;
pub mod pdf;
pub mod rmtext;
pub mod switch;
