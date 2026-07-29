fn main() {
    y(32);
}


fn x(val: i32) -> () {
    println!("hello {}",val);
}

fn y(val: i32) -> () {
    for i in 1..=val {
        println!("hello");
    }
}