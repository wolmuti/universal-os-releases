// Batteria, coperchio e luce finti per QEMU: -acpitable file=qemu.aml
// Luce a 40: si chiude il coperchio. Luce a 15: la batteria scende al 4%.
DefinitionBlock ("", "SSDT", 2, "OSU", "QEMU", 1)
{
    External (\_SB.PCI0, DeviceObj)
    Name (\LUCE, 70)
    Scope (\_SB)
    {
        Device (BAT0)
        {
            Name (_HID, EisaId ("PNP0C0A"))
            Method (_STA) { Return (0x1F) }
            Name (_BIF, Package (13) { 0, 45000, 40000, 1, 11400, 0, 0, 1, 1, "PROVA45", "1", "LiP", "OSU" })
            Method (_BST) { If (LUCE == 15) { Return (Package () { 1, 9000, 1600, 11000 }) } Return (Package () { 1, 9000, 32000, 11800 }) }
        }
        Device (ACAD) { Name (_HID, "ACPI0003") Name (_PSR, 0) }
        Device (LID0) { Name (_HID, EisaId ("PNP0C0D")) Method (_LID) { Return (LUCE != 40) } }
    }
    Scope (\_SB.PCI0)
    {
        Device (OSUV)
        {
            Name (_ADR, 0x00020007)
            Method (_DOS, 1) { }
            Device (LCD)
            {
                Name (_ADR, 0x0400)
                Method (_BCL) { Return (Package () { 80, 40, 5, 10, 15, 20, 25, 30, 35, 40, 45, 50, 55, 60, 65, 70, 75, 80, 85, 90, 95, 100 }) }
                Method (_BCM, 1) { LUCE = Arg0 Notify (\_SB.LID0, 0x80) Notify (\_SB.BAT0, 0x80) }
                Method (_BQC) { Return (LUCE) }
            }
        }
    }
}
