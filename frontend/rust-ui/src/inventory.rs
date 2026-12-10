use std::collections::{BTreeMap, BTreeSet};

#[derive(Default)]
struct Group {
    quantity: f64,
    first_price: Option<f64>,
    accounts: BTreeSet<u32>,
    batch_indices: BTreeMap<u64, usize>,
    batches: Vec<(f64, f64)>,
}

#[derive(Default)]
struct Inventory {
    success: u32,
    failed: u32,
    quantity: f64,
    value: f64,
    unpriced: f64,
    next_expiry: Option<f64>,
    groups: Vec<Group>,
}

impl Inventory {
    fn account(&mut self, success: bool) {
        if success {
            self.success += 1;
        } else {
            self.failed += 1;
        }
    }

    fn gift(&mut self, group: usize, account: u32, quantity: f64, price: f64, expiry: f64) {
        if !quantity.is_finite() || quantity <= 0.0 {
            return;
        }
        if group == self.groups.len() {
            self.groups.push(Group::default());
        }
        let group = &mut self.groups[group];
        group.quantity += quantity;
        group.accounts.insert(account);
        self.quantity += quantity;
        if price.is_finite() {
            self.value += quantity * price;
            group.first_price.get_or_insert(price);
        } else {
            self.unpriced += quantity;
        }
        if expiry > 0.0 {
            self.next_expiry = Some(self.next_expiry.map_or(expiry, |next| next.min(expiry)));
        }
        // JavaScript Map coalesced +0, -0 and missing timestamps into the perpetual batch.
        let expiry = if expiry.is_nan() || expiry == 0.0 {
            0.0
        } else {
            expiry
        };
        let index = *group
            .batch_indices
            .entry(expiry.to_bits())
            .or_insert_with(|| {
                group.batches.push((expiry, 0.0));
                group.batches.len() - 1
            });
        group.batches[index].1 += quantity;
    }
}

impl Group {
    fn sort_batches(&mut self) {
        let order = |expiry: f64| if expiry == 0.0 { f64::INFINITY } else { expiry };
        self.batches
            .sort_by(|(a, _), (b, _)| order(*a).total_cmp(&order(*b)));
    }
}

#[cfg(target_arch = "wasm32")]
mod web {
    use super::*;

    #[link(wasm_import_module = "view")]
    unsafe extern "C" {
        fn inventory_totals(
            quantity: f64,
            value: f64,
            unpriced: f64,
            next: f64,
            success: u32,
            failed: u32,
        );
        fn inventory_group(index: usize, quantity: f64, accounts: usize, price: f64);
        fn inventory_batch(index: usize, expiry: f64, quantity: f64);
        fn inventory_next_account() -> bool;
        fn inventory_record_status() -> i32;
        fn inventory_identity(gift: bool) -> usize;
        fn inventory_next_gift() -> bool;
        fn inventory_quantity() -> f64;
        fn inventory_price() -> f64;
        fn inventory_expiry_value() -> f64;
        fn inventory_new_group(fallback: *const u8, len: usize);
        fn inventory_copy_images(group: usize) -> bool;
        fn inventory_compare_names(left: usize, right: usize) -> i32;
        fn inventory_sorted_item(index: usize);
    }

    fn identity(gift: bool) -> Vec<u16> {
        let length = unsafe { inventory_identity(gift) };
        crate::web::units(length).collect()
    }

    #[unsafe(no_mangle)]
    pub extern "C" fn inventory_collect() {
        let mut inventory = Inventory::default();
        let mut accounts = BTreeMap::new();
        let mut groups = BTreeMap::new();
        let mut has_images = Vec::new();
        while unsafe { inventory_next_account() } {
            let status = unsafe { inventory_record_status() };
            if status < 0 {
                continue;
            }
            inventory.account(status == 1);
            if status != 1 {
                continue;
            }
            let next = accounts.len() as u32;
            let account = *accounts.entry(identity(false)).or_insert(next);
            while unsafe { inventory_next_gift() } {
                let quantity = unsafe { inventory_quantity() };
                if !quantity.is_finite() || quantity <= 0.0 {
                    continue;
                }
                let group = *groups.entry(identity(true)).or_insert_with(|| {
                    let fallback = "未知道具";
                    unsafe { inventory_new_group(fallback.as_ptr(), fallback.len()) };
                    has_images.push(false);
                    has_images.len() - 1
                });
                if !has_images[group] {
                    has_images[group] = unsafe { inventory_copy_images(group) };
                }
                inventory.gift(
                    group,
                    account,
                    quantity,
                    unsafe { inventory_price() },
                    unsafe { inventory_expiry_value() },
                );
            }
        }
        let mut order: Vec<_> = (0..inventory.groups.len()).collect();
        order.sort_by(|&left, &right| {
            inventory.groups[right]
                .quantity
                .total_cmp(&inventory.groups[left].quantity)
                .then_with(|| unsafe { inventory_compare_names(left, right) }.cmp(&0))
        });
        unsafe {
            inventory_totals(
                inventory.quantity,
                inventory.value,
                inventory.unpriced,
                inventory.next_expiry.unwrap_or(f64::INFINITY),
                inventory.success,
                inventory.failed,
            );
        }
        for (index, mut group) in inventory.groups.into_iter().enumerate() {
            unsafe {
                inventory_group(
                    index,
                    group.quantity,
                    group.accounts.len(),
                    group.first_price.unwrap_or(f64::NAN),
                );
            }
            group.sort_batches();
            for (expiry, quantity) in group.batches {
                unsafe {
                    inventory_batch(index, expiry, quantity);
                }
            }
        }
        for index in order {
            unsafe { inventory_sorted_item(index) };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn mixed_prices_and_duplicate_accounts_preserve_legacy_card_subtotals() {
        let mut inventory = Inventory::default();
        inventory.account(true);
        inventory.account(false);
        inventory.gift(0, 1, 3.0, f64::NAN, -0.0);
        inventory.gift(0, 2, 2.0, 0.0, 100.0);
        inventory.gift(0, 1, 1.0, 5.0, 0.0);
        inventory.gift(1, 2, -1.0, 7.0, 50.0);
        assert_eq!((inventory.success, inventory.failed), (1, 1));
        assert_eq!(
            (inventory.quantity, inventory.value, inventory.unpriced),
            (6.0, 5.0, 3.0)
        );
        assert_eq!(inventory.next_expiry, Some(100.0));
        assert_eq!(inventory.groups.len(), 1);
        let group = &mut inventory.groups[0];
        group.sort_batches();
        assert_eq!(
            (group.quantity, group.first_price, group.accounts.len()),
            (6.0, Some(0.0), 2)
        );
        assert_eq!(group.batches, [(100.0, 2.0), (0.0, 4.0)]);
    }
}
