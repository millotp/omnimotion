//! The host allocator does the work; `HEAP.free()` reports what the simulator counts the firmware's heap
//! to have left (`omnimotion_sim::heap`).

pub struct Heap(());

impl Heap {
    pub fn free(&self) -> usize {
        omnimotion_sim::heap::free()
    }
}

pub static HEAP: Heap = Heap(());
