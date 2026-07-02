#[allow(dead_code,non_camel_case_types,non_snake_case,unused_variables)]
#[derive(Debug)]
struct IpV4Addr{
    value: String,
}

#[allow(dead_code,non_camel_case_types,non_snake_case,unused_variables)]
#[derive(Debug)]
struct IpV6Addr{
    value: String,
}

#[allow(non_camel_case_types,non_snake_case,unused_variables,dead_code)]
#[derive(Debug)]
enum IpKind{
    IpV4(IpV4Addr),
    Ipv6(IpV6Addr),
}

#[allow(non_snake_case,non_camel_case_types)]
pub fn moreEnums(){
    let home: IpKind = IpKind::IpV4(IpV4Addr { value: String::from("127.0.0.1") });
    println!("{home:#?}");
}