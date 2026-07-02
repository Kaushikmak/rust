fn main() {
    let user = find_user_id(1);

    match user {
        Some(name) => println!("Found {}",name),
        None => println!("User not found"),
    }
}

fn find_user_id(id: u32) -> Option<String>{
    if id == 1{
        Some("Kaushik".to_string())
    }else{
        None
    }
}

fn get_element(arr: &[i32], index: usize) -> Option<i32>{
    if index < arr.len() {
        Some(arr[index])
    }else{
        None
    }
}

