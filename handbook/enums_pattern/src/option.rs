#[allow(non_camel_case_types,non_snake_case,dead_code,unused_variables)]
#[derive(Debug)]
enum option<T> {
    None,
    Some(T),
}

#[allow(non_camel_case_types,non_snake_case,dead_code,unused_variables)]
pub fn optionEnums(){
    let someNumber: Option<i32> = Some(5);
    let someChar: Option<char> = Some('a');

    let absent_number: Option<i32> = None; 
}
