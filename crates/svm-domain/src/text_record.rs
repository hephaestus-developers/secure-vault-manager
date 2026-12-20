//! # text_record
//!
//! Macro sinh các nhóm trường văn bản tùy chọn lồng trong `VaultItem`
//! (`CardDetails`, `IdentityDetails`, `ServerDetails`, `WifiDetails`,
//! `BankAccountDetails`, `CryptoWalletDetails`).

/// Định nghĩa một struct toàn trường `String`, kèm khóa JSON của từng trường.
/// Chuỗi rỗng nghĩa là chưa nhập và không được ghi ra JSON.
macro_rules! text_record {
    ($(#[$meta:meta])* $name:ident {
        $($(#[$field_meta:meta])* $field:ident => $key:literal,)+
    }) => {
        $(#[$meta])*
        #[derive(Debug, Clone, Default, PartialEq, Eq)]
        pub struct $name {
            $($(#[$field_meta])* pub $field: String,)+
        }

        impl $name {
            /// Mọi giá trị, để xóa trắng khỏi bộ nhớ.
            pub fn values_mut(&mut self) -> Vec<&mut String> {
                vec![$(&mut self.$field),+]
            }

            /// Chưa có trường nào được nhập.
            pub fn is_empty(&self) -> bool {
                $(self.$field.is_empty())&&+
            }

            /// Chỉ ghi các trường có giá trị.
            pub fn to_json(&self) -> $crate::json::JsonValue {
                let mut obj = $crate::json::JsonValue::new_object();
                $(if !self.$field.is_empty() {
                    obj.insert($key, $crate::json::JsonValue::String(self.$field.clone()));
                })+
                obj
            }

            /// Khôi phục từ `JsonValue`; trường vắng mặt trở thành chuỗi rỗng.
            pub fn from_json(val: &$crate::json::JsonValue) -> Self {
                Self {
                    $($field: val.get_string($key).unwrap_or_default(),)+
                }
            }
        }
    };
}
