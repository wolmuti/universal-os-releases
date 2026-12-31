// Un portatile finto, con quello che si trova in quelli veri: controllore, batteria, coperchio, luce, touchpad.
DefinitionBlock ("", "DSDT", 2, "OSU", "PROVA", 1)
{
    Name (LUCE, 70)
    Name (_S5, Package () { 5, 5, 0, 0 })
    OperationRegion (DBG, SystemIO, 0x402, 1)
    Field (DBG, ByteAcc, NoLock, Preserve) { DBGB, 8 }
    Method (_PTS, 1) { DBGB = 0x50 }
    Scope (_GPE) { Method (_L07) { DBGB = 0x47 } }
    Scope (_SB)
    {
        Device (PCI0)
        {
            Name (_HID, EisaId ("PNP0A08"))
            Name (_CID, EisaId ("PNP0A03"))
            Name (_ADR, 0)
            Name (_BBN, 0)
            Device (GFX0)
            {
                Name (_ADR, 0x00020000)
                Method (_DOS, 1) { DBGB = Arg0 }
                Device (DD1F)
                {
                    Name (_ADR, 0x0400)
                    Method (_BCL) { Return (Package () { 80, 40, 0, 10, 20, 30, 40, 50, 60, 70, 80, 90, 100 }) }
                    Method (_BCM, 1) { LUCE = Arg0 }
                    Method (_BQC) { Return (LUCE) }
                }
            }
            Device (I2C1)
            {
                Name (_ADR, 0x00150001)
                Method (FMCN) { Return (Package () { 0x80, 0xA0, 30 }) }
                Device (TPD0)
                {
                    Name (_HID, "ELAN1234")
                    Name (_CID, "PNP0C50")
                    Method (_CRS, 0, Serialized)
                    {
                        Name (B, ResourceTemplate ()
                        {
                            I2cSerialBusV2 (0x15, ControllerInitiated, 400000, AddressingMode7Bit, "\\_SB.PCI0.I2C1", 0, ResourceConsumer)
                            GpioInt (Level, ActiveLow, ExclusiveAndWake, PullUp, 0, "\\_SB.GPI0", 0, ResourceConsumer) { 3 }
                        })
                        Return (B)
                    }
                    Method (_DSM, 4, Serialized)
                    {
                        If (Arg0 == ToUUID ("3cdff6f7-4267-4555-ad05-b30a3d8938de"))
                        {
                            If (Arg2 == 0) { Return (Buffer () { 3 }) }
                            If (Arg2 == 1) { Return (0x20) }
                        }
                        Return (Buffer () { 0 })
                    }
                }
            }
            Device (GPI0) { Name (_HID, "INT3450") }
            Device (LPCB)
            {
                Name (_ADR, 0x001F0000)
                Device (EC0)
                {
                    Name (_HID, EisaId ("PNP0C09"))
                    Name (_GPE, 0x17)
                    Name (_GLK, 1)
                    Name (_CRS, ResourceTemplate ()
                    {
                        IO (Decode16, 0x62, 0x62, 0, 1)
                        IO (Decode16, 0x66, 0x66, 0, 1)
                    })
                    Name (CE, 0)
                    Method (_REG, 2) { If (Arg0 == 3) { CE = Arg1 } }
                    OperationRegion (ERAM, EmbeddedControl, 0, 0xFF)
                    Field (ERAM, ByteAcc, Lock, Preserve)
                    {
                        Offset (0x10),
                        BSTS, 8, ACIN, 1, LIDO, 1, , 6,
                        BRAT, 16, BNOW, 16, BVOL, 16, BFUL, 16, BDES, 16, BCYC, 16
                    }
                    Mutex (BATM, 7)
                    Method (_Q11) { Notify (^^^GFX0.DD1F, 0x87) }
                    Method (_Q12) { Notify (^^^GFX0.DD1F, 0x86) }
                    Method (_Q30) { Sleep (20) Notify (BAT0, 0x80) Notify (AC, 0x80) }
                    Method (_Q40) { Notify (LID0, 0x80) }
                    Device (BAT0)
                    {
                        Name (_HID, EisaId ("PNP0C0A"))
                        Name (_UID, 0)
                        Method (_STA) { If (CE) { Return (0x1F) } Return (0x0F) }
                        Method (_BIF, 0, Serialized)
                        {
                            Name (P, Package (13) { 0, 0, 0, 1, 11400, 0, 0, 1, 1, "PROVA45", "0001", "LiP", "OSU" })
                            Acquire (BATM, 0xFFFF)
                            P [1] = BDES * 10
                            P [2] = BFUL * 10
                            Release (BATM)
                            Return (P)
                        }
                        Method (_BST, 0, Serialized)
                        {
                            Name (P, Package (4) { 0, 0, 0, 0 })
                            Acquire (BATM, 0xFFFF)
                            P [0] = BSTS
                            P [1] = BRAT * 10
                            P [2] = BNOW * 10
                            P [3] = BVOL
                            Release (BATM)
                            Return (P)
                        }
                    }
                    Device (AC) { Name (_HID, "ACPI0003") Method (_PSR) { Return (ACIN) } }
                }
            }
        }
        Device (LID0) { Name (_HID, EisaId ("PNP0C0D")) Method (_LID) { Return (\_SB.PCI0.LPCB.EC0.LIDO) } }
    }
}
